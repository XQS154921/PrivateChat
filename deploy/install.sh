#!/usr/bin/env bash
# Run as root on a dedicated Debian/Ubuntu server with systemd.
set -Eeuo pipefail
readonly REPOSITORY="https://github.com/XQS154921/PrivateChat.git"
readonly SERVICE_USER="private-chat-relay"
readonly DATA_DIR="/var/lib/private-chat-relay"
readonly CONFIG_DIR="/etc/private-chat-relay"
readonly INSTALL_DIR="/opt/private-chat-relay"
readonly BIN="$INSTALL_DIR/private-chat-relay"
readonly CADDY_CONFIG="/etc/caddy/Caddyfile"

log() { printf '\n[private-chat] %s\n' "$*"; }
fail() { printf '\n[private-chat] ERROR: %s\n' "$*" >&2; exit 1; }

valid_ip() {
  python3 -c 'import ipaddress,sys
try:
    ip = ipaddress.IPv4Address(sys.argv[1])
except ValueError:
    sys.exit(1)
sys.exit(0 if ip.is_global and not ip.is_multicast and not ip.is_reserved else 1)' "$1"
}

public_ip() {
  local candidate url
  if [[ -n "${RELAY_IP:-}" ]]; then
    valid_ip "$RELAY_IP" || return 1
    printf '%s\n' "$RELAY_IP"
    return
  fi
  for url in https://api.ipify.org https://ipv4.icanhazip.com; do
    candidate=$(curl -4fsS --max-time 8 --max-filesize 64 "$url" 2>/dev/null) || continue
    if valid_ip "$candidate"; then
      printf '%s\n' "$candidate"
      return
    fi
  done
  return 1
}

wait_for_relay() {
  for _ in {1..30}; do
    if curl -fsS --max-time 3 http://127.0.0.1:8080/healthz 2>/dev/null | grep -qx ok &&
       [[ "$(curl -s --max-time 3 -o /dev/null -w '%{http_code}' http://127.0.0.1:8080/v1/members)" == 401 ]]; then
      return 0
    fi
    sleep 1
  done
  return 1
}

build_relay() {
  log "Compiling the relay. This can take several minutes."
  export PATH="/root/.cargo/bin:$PATH"
  if [[ ! -x /root/.cargo/bin/rustup ]]; then
    curl --proto '=https' --tlsv1.2 -fsSL --retry 3 https://sh.rustup.rs -o "$work/rustup.sh"
    sh "$work/rustup.sh" -y --profile minimal --default-toolchain none --no-modify-path
  fi
  git clone --depth 1 --branch main "$REPOSITORY" "$work/source"
  (
    cd "$work/source"
    log "Building $(git rev-parse --short HEAD)"
    rustup toolchain install "$(awk -F'"' '/^channel =/ {print $2}' rust-toolchain.toml)" --profile minimal
    CARGO_BUILD_JOBS=1 CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_LTO=false \
      cargo build --locked --release -p private-chat-relay
  )
  install -o root -g root -m 0755 "$work/source/target/release/private-chat-relay" "$work/relay.new"
}

# Passwords travel only through the hidden terminal prompt and a pipe to the new binary.
prompt_admin_hash() {
  set +x
  local first second
  IFS= read -r -s -p "New administrator password (12-128 characters): " first </dev/tty || return 1
  printf '\n' >&2
  IFS= read -r -s -p "Confirm administrator password: " second </dev/tty || return 1
  printf '\n' >&2
  [[ "$first" == "$second" ]] || { printf 'Passwords do not match.\n' >&2; return 1; }
  printf '%s\n' "$first" | "$work/relay.new" --hash-admin-password
}

prepare_admin_config() {
  local mode=$1 hash
  case "$mode" in
    --admin-password)
      hash=$(prompt_admin_hash) || fail "Cannot set administrator password."
      [[ "$hash" == '$argon2id$'* ]] || fail "Unexpected password hash."
      ;;
    off) ;;
    *) fail "Use --admin-password or off." ;;
  esac
  sed -E '/^[[:space:]]*RELAY_ADMIN_(MAILBOX_ID|PASSWORD_HASH)[[:space:]]*=/d' \
    "$CONFIG_DIR/relay.env" > "$work/admin.env"
  if [[ "$mode" == --admin-password ]]; then
    printf '\nRELAY_ADMIN_PASSWORD_HASH=%s\n' "$hash" >> "$work/admin.env"
  fi
}

upgrade_relay() {
  local backup
  [[ -x "$BIN" && -f "$CONFIG_DIR/relay.env" && -f "$DATA_DIR/relay.sqlite" ]] ||
    fail "Existing installation not found. Run without --upgrade to install."
  systemctl is-active --quiet private-chat-relay || fail "Existing relay is not running."
  build_relay
  if [[ -n "${1:-}" ]]; then prepare_admin_config "$1"; fi
  backup=$(mktemp -d "$INSTALL_DIR/backup-$(date -u +%Y%m%dT%H%M%SZ)-XXXXXXXX")
  cp -a "$BIN" "$backup/relay"
  cp -a "$CONFIG_DIR/relay.env" "$backup/relay.env"
  python3 - "$DATA_DIR/relay.sqlite" "$backup/relay.sqlite" <<'PY'
import sqlite3, sys
with sqlite3.connect("file:" + sys.argv[1] + "?mode=ro", uri=True) as src, sqlite3.connect(sys.argv[2]) as dst:
    src.backup(dst)
    if dst.execute("PRAGMA quick_check").fetchone()[0] != "ok":
        raise RuntimeError("Database backup check failed")
PY
  log "Backup verified: $backup"
  if [[ -f "$work/admin.env" ]]; then
    install -o root -g "$SERVICE_USER" -m 0640 "$work/admin.env" "$CONFIG_DIR/relay.env.new"
    mv -f "$CONFIG_DIR/relay.env.new" "$CONFIG_DIR/relay.env"
  fi
  mv -f "$work/relay.new" "$BIN"
  if ! systemctl restart private-chat-relay || ! wait_for_relay; then
    log "Upgrade failed. Restoring the previous program."
    cp -a "$backup/relay.env" "$CONFIG_DIR/relay.env"
    cp -a "$backup/relay" "$work/restore"
    mv -f "$work/restore" "$BIN"
    systemctl restart private-chat-relay
    fail "Inspect journalctl -u private-chat-relay. The database backup is in $backup."
  fi
  log "Relay updated. Registration settings and HTTPS configuration preserved."
}

install_caddy() {
  log "Installing Caddy"
  curl -fsSL --retry 3 https://dl.cloudsmith.io/public/caddy/stable/gpg.key -o "$work/caddy.key"
  gpg --batch --dearmor -o "$work/caddy.gpg" "$work/caddy.key"
  curl -fsSL --retry 3 https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt -o "$work/caddy.list"
  install -m 0644 "$work/caddy.gpg" /usr/share/keyrings/caddy-stable-archive-keyring.gpg
  install -m 0644 "$work/caddy.list" /etc/apt/sources.list.d/caddy-stable.list
  apt-get update
  apt-get install -y --no-install-recommends caddy
}

write_caddyfile() {
  cat <<EOF
# Managed by Private Chat
{
    acme_ca https://acme-v02.api.letsencrypt.org/directory
    default_sni ${1}
}

${1} {
    tls {
        issuer acme {
            profile shortlived
        }
    }
    encode zstd gzip
    reverse_proxy 127.0.0.1:8080
}
EOF
}

setup_https() {
  local ip="$1"
  write_caddyfile "$ip" > "$work/Caddyfile"
  caddy validate --config "$work/Caddyfile" --adapter caddyfile
  if [[ -f "$CADDY_CONFIG" ]]; then
    cp -a "$CADDY_CONFIG" "$CADDY_CONFIG.backup.$(date -u +%Y%m%dT%H%M%SZ)"
  fi
  install -m 0644 "$work/Caddyfile" "$CADDY_CONFIG"
  if command -v ufw >/dev/null && LC_ALL=C ufw status | grep -q '^Status: active'; then
    ufw allow 80/tcp
    ufw allow 443/tcp
  fi
  systemctl enable caddy
  systemctl restart caddy
  log "Waiting for a public certificate. Allow inbound TCP 80 and 443 in your cloud firewall."
  for _ in {1..36}; do
    if curl -fsS --max-time 8 "https://$ip/healthz" 2>/dev/null | grep -qx ok; then
      log "Deployment complete. Relay URL: https://$ip"
      return 0
    fi
    sleep 10
  done
  fail "Local relay is running. Check public IP $ip, TCP 80/443 and journalctl -u caddy -n 60."
}

install_relay() {
  local ip admin_hash=""
  if [[ "${1:-}" == --admin-password && ( -e "$BIN" || -e "$CONFIG_DIR/relay.env" ) ]]; then
    fail "For an existing service use --upgrade --admin-password."
  fi
  if [[ -e "$CADDY_CONFIG" ]] && ! grep -qxF '# Managed by Private Chat' "$CADDY_CONFIG"; then
    fail "Existing Caddy configuration detected. Use --upgrade for an existing relay, or use a dedicated server."
  fi
  ip=$(public_ip) || fail "Could not determine public IPv4. Set RELAY_IP explicitly."
  log "Public IPv4: $ip"
  if ! getent passwd "$SERVICE_USER" >/dev/null; then
    useradd --system --user-group --home "$DATA_DIR" --shell /usr/sbin/nologin "$SERVICE_USER"
  fi
  install -d -o "$SERVICE_USER" -g "$SERVICE_USER" -m 0750 "$DATA_DIR"
  install -d -o root -g "$SERVICE_USER" -m 0750 "$CONFIG_DIR"
  if [[ ! -x "$BIN" ]]; then
    build_relay
    if [[ "${1:-}" == --admin-password ]]; then
      admin_hash=$(prompt_admin_hash) || fail "Cannot set administrator password."
      [[ "$admin_hash" == '$argon2id$'* ]] || fail "Unexpected password hash."
    fi
    mv -f "$work/relay.new" "$BIN"
  else
    log "Reusing installed relay. Use --upgrade to update the program."
  fi
  if [[ ! -e "$CONFIG_DIR/relay.env" ]]; then
    printf 'RELAY_BIND=127.0.0.1:8080\nRELAY_DATA_DIR=%s\nRELAY_MAX_STORAGE_GIB=12\n' \
      "$DATA_DIR" > "$work/relay.env"
    if [[ -n "$admin_hash" ]]; then
      printf 'RELAY_ADMIN_PASSWORD_HASH=%s\n' "$admin_hash" >> "$work/relay.env"
    fi
    install -o root -g "$SERVICE_USER" -m 0640 "$work/relay.env" "$CONFIG_DIR/relay.env"
    log "Open registration: anyone who can reach this server can join and see member names."
  fi
  if [[ -f "$work/source/deploy/private-chat-relay.service" ]]; then
    install -m 0644 "$work/source/deploy/private-chat-relay.service" /etc/systemd/system/private-chat-relay.service
  elif [[ ! -f /etc/systemd/system/private-chat-relay.service ]]; then
    fail "Relay unit missing. Restore the service file from deploy/private-chat-relay.service."
  fi
  systemctl daemon-reload
  systemctl enable --now private-chat-relay
  wait_for_relay || fail "Local relay did not become ready. Inspect journalctl -u private-chat-relay."
  if ! command -v caddy >/dev/null; then install_caddy; fi
  setup_https "$ip"
}

main() {
  [[ "$#" -eq 0 || ( "$#" -eq 1 && ( "$1" == --upgrade || "$1" == --admin-password ) ) ||
     ( "$#" -eq 2 && "$1" == --upgrade && ( "$2" == --admin-password || "$2" == off ) ) ]] ||
    fail "Usage: bash install.sh [--admin-password | --upgrade [--admin-password|off]]"
  [[ $(id -u) == 0 ]] || fail "Run as root."
  [[ $(uname -m) =~ ^(x86_64|aarch64)$ ]] || fail "Expected x86_64 or aarch64."
  [[ -d /run/systemd/system && -r /etc/os-release ]] || fail "A Debian/Ubuntu server with systemd is required."
  # shellcheck disable=SC1091
  . /etc/os-release
  [[ "${ID:-}" == debian || "${ID:-}" == ubuntu ]] || fail "Debian or Ubuntu is required."
  export DEBIAN_FRONTEND=noninteractive HOME=/root
  umask 022
  log "Installing dependencies"
  apt-get update
  apt-get install -y --no-install-recommends ca-certificates curl git gnupg build-essential pkg-config python3 util-linux passwd
  exec 8>/run/private-chat-relay-upgrade.lock
  flock -n 8 || fail "Another installation is in progress."
  install -d -o root -g root -m 0755 "$INSTALL_DIR"
  work=$(mktemp -d "$INSTALL_DIR/.build.XXXXXXXX")
  trap 'rm -rf -- "$work"' EXIT
  if [[ "${1:-}" == --upgrade ]]; then
    upgrade_relay "${2:-}"
  else
    install_relay "${1:-}"
  fi
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
