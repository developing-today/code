#!/usr/bin/env bash
# Usage: bash verify.sh (no arguments).
# Build the program, web and stdio adapters and compare their fixture results.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "Usage: verify.sh" >&2
  echo "Error: unaccounted argument(s): $*" >&2
  exit 1
fi

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
id_root="$(cd "$script_dir/../.." && pwd)"
out="$(mktemp -d "${TMPDIR:-/tmp}/stitch-row-counter.XXXXXXXX")"
trap 'rm -rf -- "$out"' EXIT

python3 "$id_root/scripts/roc-kit.py" build "$script_dir" --target all --output "$out"
node "$script_dir/verify.test.mjs" \
  "$out/stitch-row-counter.wasm" \
  "$out/stitch-row-counter.html" \
  "$out/stitch-row-counter"
