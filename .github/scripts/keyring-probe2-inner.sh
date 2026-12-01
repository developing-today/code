#!/usr/bin/env bash
set -uo pipefail
export KEYRING_CACHE_KEY="keyring-auto-unlock-test-v1"
PW="probe pw 42"
STASH="nixos/services/keyring-auto-unlock/keyring-password-stash.sh"
echo "--- before link:"; keyctl show @s 2>&1 | head -4
keyctl link @u @s && echo "link ok"
echo "--- after link:"; keyctl show @s 2>&1 | head -5
printf "%s\n" "${PW}" | KEYRING_STASH_USER="$(id -un)" bash "${STASH}" >/dev/null
KID="$(keyctl search @u user "${KEYRING_CACHE_KEY}" 2>/dev/null)" || KID=""
echo "kid=${KID}"
keyctl describe "${KID}" 2>&1
echo "pipe: [$(keyctl pipe "${KID}" 2>&1)] exit=$?"
keyctl unlink "${KID}" @u 2>/dev/null || true
