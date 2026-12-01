#!/usr/bin/env bash
# Print the exact bun.lock diff produced by the #18148 override so it can
# be committed to the branch verbatim.
set -u
cd .opencode
nix --extra-experimental-features "nix-command flakes" run nixpkgs#bun -- install >/dev/null 2>&1
echo "INSTALL_RC=$?"
cd ..
git diff -- .opencode/bun.lock
echo "LOCKDIFF_DONE"
