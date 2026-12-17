#!/usr/bin/env bash
# Run in a temporary tree. No real package, service, network or firewall changes.
set -Eeuo pipefail
cd "$(dirname "$0")/.."
bash -n deploy/install.sh
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
mkdir -p "$sandbox"/{opt/private-chat-relay,etc/caddy,etc/systemd/system,var/lib,work}
sed -e 's|/opt/private-chat-relay|'"$sandbox"'/opt/private-chat-relay|g' \
    -e 's|/etc/|'"$sandbox"'/etc/|g' \
    -e 's|/var/lib/private-chat-relay|'"$sandbox"'/var/lib/private-chat-relay|g' \
    deploy/install.sh > "$sandbox/fixture.sh"
# shellcheck source=install.sh
source "$sandbox/fixture.sh"
[[ "$INSTALL_DIR" == "$sandbox/opt/private-chat-relay" && "$CADDY_CONFIG" == "$sandbox/etc/caddy/Caddyfile" ]]
work="$sandbox/work"
if [[ "$(uname -s)" == MINGW* ]]; then
  python3() { python "$@"; }
fi
export RELAY_IP=1.1.1.1
[[ "$(public_ip)" == 1.1.1.1 ]]
for bad in '10.0.0.2' '127.0.0.1' '224.0.0.1' '8.8.8.8;echo oops' invalid; do
  if RELAY_IP="$bad" public_ip; then exit 1; fi
done
unset RELAY_IP
curl() {
  case "$*" in
    *api.ipify.org*) printf 'bad address\n' ;;
    *icanhazip.com*) printf '1.1.1.1\n' ;;
    *v1/members*) printf 401 ;;
    *healthz*) printf 'ok\n' ;;
    *) exit 1 ;;
  esac
}
systemctl() { :; }
caddy() { :; }
ufw() { :; }
install_caddy() { :; }
getent() { return 0; }
install() {
  local make_dir=0
  while (( $# )); do
    case "$1" in
      -d) make_dir=1; shift ;;
      -o|-g|-m) shift 2 ;;
      *) break ;;
    esac
  done
  if (( make_dir )); then mkdir -p "$1"; else cp "$1" "$2"; fi
}
build_relay() {
  mkdir -p "$work/source/deploy"
  cp deploy/private-chat-relay.service "$work/source/deploy/"
  printf '#!/bin/sh\n%s\n' "$build_version" > "$work/relay.new"
  chmod 755 "$work/relay.new"
}
build_version=v1
install_relay
grep -qxF '    default_sni 1.1.1.1' "$CADDY_CONFIG"
grep -qxF '    reverse_proxy 127.0.0.1:8080' "$CADDY_CONFIG"
! grep -q RELAY_ENROLLMENT_TOKEN "$CONFIG_DIR/relay.env" || exit 1
echo 'RELAY_ENROLLMENT_TOKEN=example-test-configuration-keep-on-upgrade' >> "$CONFIG_DIR/relay.env"
cp "$CONFIG_DIR/relay.env" "$sandbox/expected.env"
build_version=v2
install_relay
grep -qx v1 "$BIN"
cmp "$CONFIG_DIR/relay.env" "$sandbox/expected.env"
echo '# custom proxy' > "$CADDY_CONFIG"
if ( set -e; install_relay ) 2>/dev/null; then exit 1; fi
grep -qxF '# custom proxy' "$CADDY_CONFIG"
python3 - "$DATA_DIR/relay.sqlite" <<'PY'
import sqlite3,sys
with sqlite3.connect(sys.argv[1]) as db:
    db.execute("CREATE TABLE history(id INTEGER)")
    db.execute("INSERT INTO history VALUES(42)")
PY
prompt_admin_hash() { return 1; }
if ( set -e; prepare_admin_config --admin-password ) 2>/dev/null; then exit 1; fi
cmp "$CONFIG_DIR/relay.env" "$sandbox/expected.env"
prompt_admin_hash() { printf '%s\n' '$argon2id$test-only'; }
echo 'RELAY_ADMIN_MAILBOX_ID=obsolete' >> "$CONFIG_DIR/relay.env"
upgrade_relay --admin-password
grep -qxF 'RELAY_ADMIN_PASSWORD_HASH=$argon2id$test-only' "$CONFIG_DIR/relay.env"
! grep -q RELAY_ADMIN_MAILBOX_ID "$CONFIG_DIR/relay.env" || exit 1
prepare_admin_config off
! grep -q RELAY_ADMIN_PASSWORD_HASH "$work/admin.env" || exit 1
grep -qxF 'RELAY_ENROLLMENT_TOKEN=example-test-configuration-keep-on-upgrade' "$CONFIG_DIR/relay.env"
cp "$CONFIG_DIR/relay.env" "$sandbox/expected.env"
grep -qx v2 "$BIN"
cmp "$CONFIG_DIR/relay.env" "$sandbox/expected.env"
grep -qxF '# custom proxy' "$CADDY_CONFIG"
build_version=v3
wait_for_relay() { return 1; }
if ( set -e; upgrade_relay off ) 2>/dev/null; then exit 1; fi
cmp "$CONFIG_DIR/relay.env" "$sandbox/expected.env"
grep -qx v2 "$BIN"
python3 - "$INSTALL_DIR"/backup-*/relay.sqlite "$DATA_DIR/relay.sqlite" <<'PY'
import sqlite3,sys
assert len(sys.argv)==4
for path in sys.argv[1:]:
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT id FROM history").fetchone()==(42,)
PY
echo 'PASS installer, IP fallback, repeat install, Caddy protection, SQLite backup, upgrade and rollback.'
