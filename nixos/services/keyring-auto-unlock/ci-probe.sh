#!/usr/bin/env bash
# ci-probe.sh — lane 0900-HE probe for #17824: run the keyring suite
# under a nix-provided gnome-keyring/dbus/keyutils/systemd venue.
set -uo pipefail
cd "$(dirname "$0")/../../.." || exit 2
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
nix shell nixpkgs#gnome-keyring nixpkgs#dbus nixpkgs#keyutils nixpkgs#systemd --command bash nixos/services/keyring-auto-unlock/keyring-auto-unlock.test.sh 2>&1 | tee probe-output.txt
rc=${PIPESTATUS[0]}
echo "PROBE_SUITE_RC=${rc}"
if [ "${rc}" -eq 0 ]; then echo "PROBE_OK_17824"; else echo "PROBE_FAIL_17824 rc=${rc}"; fi
exit "${rc}"
