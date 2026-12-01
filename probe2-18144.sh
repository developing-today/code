#!/usr/bin/env bash
# Probe v2 for #18144: capture the exact shfmt error for the one failing file.
set -u
F=".github/scripts/run-keyring-auto-unlock-test.sh"
SHFMT="nix --extra-experimental-features nix-command flakes run nixpkgs#shfmt --"
$SHFMT --version 2>/dev/null || true
echo "--- bash -n ---"
bash -n "$F" && echo "BASH_N_OK" || echo "BASH_N_FAIL rc=$?"
echo "--- shfmt plain (stdout to /dev/null, stderr shown) ---"
$SHFMT -i 2 -s "$F" >/dev/null
echo "PLAIN_RC=$?"
echo "--- shfmt -d first 30 lines of stderr+diff ---"
$SHFMT -i 2 -s -d "$F" 2>&1 | head -n 30
echo "DIFF_RC=${PIPESTATUS[0]}"
echo "--- shfmt -w on a copy ---"
cp "$F" /tmp/culprit-copy.sh
$SHFMT -i 2 -s -w /tmp/culprit-copy.sh
echo "WRITE_RC=$?"
echo "PROBE2_DONE"
