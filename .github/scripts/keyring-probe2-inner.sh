#!/usr/bin/env bash
set -uo pipefail
export KEYRING_CACHE_KEY="keyring-auto-unlock-test-v1"
PW="probe pw 42"
STASH="nixos/services/keyring-auto-unlock/keyring-password-stash.sh"
echo "uid=$(id -u) user=$(id -un)"
echo "--- session keyring:"; keyctl show @s 2>&1 | head -5
printf "%s\n" "${PW}" | KEYRING_STASH_USER="$(id -un)" bash "${STASH}" >/dev/null
KID="$(keyctl search @u user "${KEYRING_CACHE_KEY}" 2>/dev/null)" || KID=""
echo "kid=${KID}"
keyctl describe "${KID}" 2>&1
echo "pipe attempt:"; keyctl pipe "${KID}" 2>&1; echo "pipe-exit=$?"
echo "--- with new_session wrapper:"
keyctl new_session bash -c '
  printf "%s\n" "probe pw 42" | KEYRING_STASH_USER="$(id -un)" bash nixos/services/keyring-auto-unlock/keyring-password-stash.sh >/dev/null
  KID="$(keyctl search @u user keyring-auto-unlock-test-v1)"
  echo "kid=$KID"; keyctl describe "$KID"; keyctl pipe "$KID"; echo " pipe-exit=$?"
' 2>&1
keyctl unlink "${KID}" @u 2>/dev/null || true
