#!/usr/bin/env bash
# ci-diag.sh — lane 0900-HE diagnostic for #17824: why does the nix
# gnome-keyring-daemon not create its control socket in this venue?
set -uo pipefail
cd "$(dirname "$0")/../../.." || exit 2
if [ "${PROBE_INNER:-0}" != "1" ]; then
  echo "DIAG_START $(date -u +%FT%TZ)"
  set -o pipefail
  PROBE_INNER=1 nix shell nixpkgs#gnome-keyring nixpkgs#dbus nixpkgs#keyutils nixpkgs#systemd --command bash nixos/services/keyring-auto-unlock/ci-diag.sh 2>&1 | tail -60
  echo "DIAG_RC=${PIPESTATUS[0]}"
  exit 0
fi
SHIM_DIR="$(mktemp -d)"
REAL_DRS="$(command -v dbus-run-session)"
SESSION_CONF="$(cd "$(dirname "${REAL_DRS}")/../share/dbus-1" && pwd)/session.conf"
{
  printf '#!/usr/bin/env bash\n'
  printf 'exec %s --config-file %s "$@"\n' "${REAL_DRS}" "${SESSION_CONF}"
} > "${SHIM_DIR}/dbus-run-session"
chmod +x "${SHIM_DIR}/dbus-run-session"
GK_SHARE="$(cd "$(dirname "$(command -v gnome-keyring-daemon)")/../share" && pwd)"
export XDG_DATA_DIRS="${GK_SHARE}:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export PATH="${SHIM_DIR}:${PATH}"
T="$(mktemp -d)"
mkdir -p "${T}/home" "${T}/run"
cat > "${T}/inner.sh" <<'INNER'
set -uo pipefail
echo "bus address: ${DBUS_SESSION_BUS_ADDRESS:-unset}"
gnome-keyring-daemon --foreground --components=secrets >"${T}/daemon.log" 2>&1 &
DPID=$!
sleep 3
echo "daemon alive? $(kill -0 ${DPID} 2>/dev/null && echo yes || echo no)"
ls -la "${XDG_RUNTIME_DIR}" "${XDG_RUNTIME_DIR}/keyring" 2>&1
busctl --user list 2>&1 | head -20
echo "--- daemon log ---"
cat "${T}/daemon.log"
kill -9 ${DPID} 2>/dev/null || true
INNER
env HOME="${T}/home" XDG_RUNTIME_DIR="${T}/run" T="${T}" dbus-run-session -- bash "${T}/inner.sh"
echo "DIAG_INNER_DONE"
