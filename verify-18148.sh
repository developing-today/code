#!/usr/bin/env bash
# Verify for #18148: with the cross-spawn@7.0.6 -> 7.1.0 override in
# .opencode/package.json, bun install succeeds and the regenerated
# bun.lock resolves cross-spawn to 7.1.0 (no 7.0.6 package entry left).
set -u
cd .opencode
nix --extra-experimental-features "nix-command flakes" run nixpkgs#bun -- install 2>&1 | tail -n 5
echo "BUN_INSTALL_RC=${PIPESTATUS[0]}"
echo "--- cross-spawn lock entries ---"
grep -n '"cross-spawn": \[' bun.lock || true
grep -n 'cross-spawn@' bun.lock | head -n 10 || true
if grep -q 'cross-spawn@7.1.0' bun.lock && ! grep -q '"cross-spawn": \["cross-spawn@7.0.6"' bun.lock; then
  echo "VERIFY_CROSS_SPAWN_710_OK"
else
  echo "VERIFY_CROSS_SPAWN_710_FAIL"
fi
cd ..
git diff --stat
echo "VERIFY_DONE"
