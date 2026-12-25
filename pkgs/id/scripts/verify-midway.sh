#!/usr/bin/env bash
# Usage: bash verify-midway.sh (no arguments), in starter-tools.nix.
set -euo pipefail
if (($#)); then
  echo "Unexpected argument: $1" >&2
  exit 2
fi
# Resolve symlinks before anchoring (#23921): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would run/certify the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  echo "error: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 1
fi
cd "$(dirname "$script_path")/.."
python3 -I scripts/app_roster.py --check
python3 ../id-explorer/catalog.py --check
node --test examples/roc-web-wasm/test/midway-controls.test.mjs
games=$(node --input-type=module -e 'import {midway} from "./examples/roc-web-wasm/web/midway.mjs"; console.log([...midway.keys()].join("\n"))')
while read -r app; do
  printf '\n=== %s\n' "$app"
  roc test "apps/$app/program/main.roc"
  for host in web program stdio; do
    bash "apps/$app/$host/build.sh"
  done
done <<<"$games"
node examples/roc-web-wasm/test/midway.mjs
node examples/roc-web-wasm/test/loomdeep.mjs
