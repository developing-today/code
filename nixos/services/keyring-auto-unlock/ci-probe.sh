#!/usr/bin/env bash
# ci-probe.sh — lane 0900-HE probe for #17824: run the keyring suite
# under a nix-provided gnome-keyring/dbus/keyutils/systemd venue.
set -uo pipefail
cd "$(dirname "$0")/../../.." || exit 2

if [ "${PROBE_INNER:-0}" != "1" ]; then
  echo "PROBE_START $(date -u +%FT%TZ)"
  command -v nix || { echo "PROBE_FAIL no nix on PATH"; exit 2; }
  nix --version
  BIN_DIR="$(mktemp -d)"
  for pair in "keyring-password-stash.sh keyring-password-stash" "keyring-auto-unlock.sh keyring-auto-unlock"; do
    set -- $pair
    { printf '#!/usr/bin/env bash\n'; cat "nixos/services/keyring-auto-unlock/$1"; } > "${BIN_DIR}/$2"
    chmod +x "${BIN_DIR}/$2"
  done
  export STASH_BIN="${BIN_DIR}/keyring-password-stash"
  export UNLOCK_BIN="${BIN_DIR}/keyring-auto-unlock"
  echo "wrappers ready: ${STASH_BIN} ${UNLOCK_BIN}"
  set -o pipefail
  PROBE_INNER=1 nix shell nixpkgs#gnome-keyring nixpkgs#dbus nixpkgs#keyutils nixpkgs#systemd --command bash nixos/services/keyring-auto-unlock/ci-probe.sh 2>&1 | tee probe-output.txt
  rc=${PIPESTATUS[0]}
  echo "PROBE_SUITE_RC=${rc}"
  if [ "${rc}" -eq 0 ]; then echo "PROBE_OK_17824"; else echo "PROBE_FAIL_17824 rc=${rc}"; fi
  exit "${rc}"
fi

# Inner: inside the nix shell. The nix dbus-run-session cannot find
# /etc/dbus-1/session.conf on the Ubuntu runner, so shim it with the
# store session.conf. gnome-keyring share joins XDG_DATA_DIRS so the
# Secret Service name can be found.
SHIM_DIR="$(mktemp -d)"
REAL_DRS="$(command -v dbus-run-session)"
SESSION_CONF="$(cd "$(dirname "${REAL_DRS}")/../share/dbus-1" && pwd)/session.conf"
[ -f "${SESSION_CONF}" ] || { echo "PROBE_FAIL no nix session.conf at ${SESSION_CONF}"; exit 2; }
{
  printf '#!/usr/bin/env bash\n'
  printf 'exec %s --config-file %s "$@"\n' "${REAL_DRS}" "${SESSION_CONF}"
} > "${SHIM_DIR}/dbus-run-session"
chmod +x "${SHIM_DIR}/dbus-run-session"
GK_SHARE="$(cd "$(dirname "$(command -v gnome-keyring-daemon)")/../share" && pwd)"
export XDG_DATA_DIRS="${GK_SHARE}:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export PATH="${SHIM_DIR}:${PATH}"
echo "inner venue: dbus-run-session shim -> ${SESSION_CONF}; XDG_DATA_DIRS=${XDG_DATA_DIRS}"
command -v gnome-keyring-daemon keyctl busctl dbus-run-session
exec bash nixos/services/keyring-auto-unlock/keyring-auto-unlock.test.sh
