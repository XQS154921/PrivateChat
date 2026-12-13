#!/usr/bin/env bash
set -Eeuo pipefail

# One-command installer for the self-hosted relay on Debian/Ubuntu x86_64.
# Run as root. The relay source is built locally and listens only on loopback.

readonly RELAY_IP="8.208.24.9"
readonly REPOSITORY="https://github.com/XQS154921/1.git"
readonly SERVICE_USER="private-chat-relay"
readonly DATA_DIR="/var/lib/private-chat-relay"
readonly CONFIG_DIR="/etc/private-chat-relay"
readonly INSTALL_DIR="/opt/private-chat-relay"

log() { printf '\n[private-chat] %s\n' "$*"; }
fail() { printf '\n[private-chat] ERROR: %s\n' "$*" >&2; exit 1; }

[[ "$(id -u)" -eq 0 ]] || fail "Please run this installer as root."
[[ "$(uname -m)" == "x86_64" ]] || fail "This installer currently supports x86_64 only."
[[ -r /etc/os-release ]] || fail "Cannot identify this Linux distribution."
# shellcheck disable=SC1091
. /etc/os-release
[[ "${ID:-}" == "debian" || "${ID:-}" == "ubuntu" ]] || fail "Debian or Ubuntu is required."

log "Installing build and HTTPS prerequisites"
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends ca-certificates curl git gnupg build-essential pkg-config debian-keyring debian-archive-keyring apt-transport-https openssl

log "Installing the official stable Caddy package"
curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/gpg.key' \
  | gpg --dearmor --yes -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt' \
  > /etc/apt/sources.list.d/caddy-stable.list
chmod o+r /usr/share/keyrings/caddy-stable-archive-keyring.gpg /etc/apt/sources.list.d/caddy-stable.list
apt-get update
apt-get install -y --no-install-recommends caddy

log "Installing Rust and building the relay (this may take several minutes)"
if [[ ! -x /root/.cargo/bin/rustup ]]; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain 1.100.1
fi
export PATH="/root/.cargo/bin:$PATH"
rustup toolchain install 1.100.1 --profile minimal

build_dir="$(mktemp -d /tmp/private-chat-relay-build.XXXXXX)"
cleanup() { rm -rf -- "$build_dir"; }
trap cleanup EXIT
git clone --depth 1 --branch main "$REPOSITORY" "$build_dir/source"
cd "$build_dir/source"
CARGO_BUILD_JOBS=1 CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_LTO=false \
  cargo build --locked --release -p private-chat-relay

log "Installing the relay service and preserving its data/config if already present"
if ! getent passwd "$SERVICE_USER" >/dev/null; then
  useradd --system --home "$DATA_DIR" --shell /usr/sbin/nologin "$SERVICE_USER"
fi
install -d -o "$SERVICE_USER" -g "$SERVICE_USER" -m 0750 "$DATA_DIR"
install -d -o root -g "$SERVICE_USER" -m 0750 "$CONFIG_DIR"
install -d -o root -g root -m 0755 "$INSTALL_DIR"
install -o root -g root -m 0755 target/release/private-chat-relay "$INSTALL_DIR/private-chat-relay"

if [[ ! -f "$CONFIG_DIR/relay.env" ]]; then
  token="$(openssl rand -hex 32)"
  umask 027
  printf 'RELAY_ENROLLMENT_TOKEN=%s\nRELAY_BIND=127.0.0.1:8080\nRELAY_DATA_DIR=%s\nRELAY_MAX_STORAGE_GIB=12\n' \
    "$token" "$DATA_DIR" > "$CONFIG_DIR/relay.env"
  chown root:"$SERVICE_USER" "$CONFIG_DIR/relay.env"
  chmod 0640 "$CONFIG_DIR/relay.env"
  unset token
fi

install -o root -g root -m 0644 "$build_dir/source/deploy/private-chat-relay.service" \
  /etc/systemd/system/private-chat-relay.service
systemctl daemon-reload
systemctl enable --now private-chat-relay
systemctl restart private-chat-relay
curl --fail --silent --show-error http://127.0.0.1:8080/healthz >/dev/null \
  || fail "Relay did not pass its local health check; inspect journalctl -u private-chat-relay."

if [[ -f /etc/caddy/Caddyfile ]]; then
  cp -a /etc/caddy/Caddyfile "/etc/caddy/Caddyfile.backup.$(date -u +%Y%m%dT%H%M%SZ)"
fi
cat > /etc/caddy/Caddyfile <<EOF
{
    acme_ca https://acme-v02.api.letsencrypt.org/directory
}

${RELAY_IP} {
    tls {
        issuer acme {
            profile shortlived
        }
    }
    encode zstd gzip
    reverse_proxy 127.0.0.1:8080
}
EOF
caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile

# If UFW is already active, allow HTTPS and the ACME HTTP challenge. Do not
# enable UFW automatically because doing so could lock the owner out of SSH.
if command -v ufw >/dev/null 2>&1 && ufw status | grep -q '^Status: active'; then
  ufw allow 80/tcp
  ufw allow 443/tcp
fi

systemctl enable --now caddy
systemctl restart caddy

log "Waiting for the public HTTPS health check"
healthy=0
for _ in $(seq 1 36); do
  if curl --fail --silent --show-error --max-time 8 "https://${RELAY_IP}/healthz" 2>/dev/null | grep -q '^ok$'; then
    healthy=1
    break
  fi
  sleep 10
done

if [[ "$healthy" -ne 1 ]]; then
  printf '\nThe local relay is running, but public HTTPS is not ready yet.\n' >&2
  printf 'Check Alibaba Cloud firewall inbound TCP ports 80 and 443, then run:\n' >&2
  printf '  journalctl -u caddy -n 60 --no-pager\n' >&2
  exit 2
fi

log "Deployment complete"
printf 'Relay URL: https://%s\n' "$RELAY_IP"
printf 'Health check: https://%s/healthz\n' "$RELAY_IP"
printf 'Enrollment key is stored locally in %s/relay.env (do not post it publicly).\n' "$CONFIG_DIR"
printf 'To display it on this server when you are ready to register: grep ^RELAY_ENROLLMENT_TOKEN= %s/relay.env\n' "$CONFIG_DIR"
printf 'Keep Caddy running so its short-lived IP certificate can renew automatically.\n'
