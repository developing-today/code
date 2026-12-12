#!/usr/bin/env bash
# Usage: bash verify-midway.sh (no arguments), in starter-tools.nix.
set -euo pipefail
if (($#)); then echo "Unexpected argument: $1" >&2; exit 2; fi
cd "$(dirname "${BASH_SOURCE[0]}")/.."
python3 -I scripts/app_roster.py --check
python3 ../id-explorer/catalog.py --check
node --test examples/roc-web-wasm/test/midway-controls.test.mjs
for app in faultline switchback tide-lines lantern-karts emberhold bellhop-peak prism-quay drift-salvage cairn; do
  printf '\n=== %s\n' "$app"
  roc test "apps/$app/program/main.roc"
  for host in web program stdio; do
    bash "apps/$app/$host/build.sh"
  done
done
node examples/roc-web-wasm/test/midway.mjs
