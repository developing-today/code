#!/usr/bin/env bash
set -u
cd "$(dirname "$0")/pkgs/id/browser"
echo PROBE_IDB_START
nix --extra-experimental-features "nix-command flakes" shell nixpkgs#nodejs nixpkgs#chromium --command bash -c "export CHROMIUM_BIN=\$(which chromium); node --version; echo CHROMIUM_BIN=\$CHROMIUM_BIN; node --experimental-transform-types --test test/indexeddb_conformance.test.ts"
echo "PROBE_IDB_EXIT=$?"
echo PROBE_IDB_DONE
