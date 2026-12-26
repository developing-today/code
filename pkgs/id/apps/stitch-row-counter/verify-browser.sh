#!/usr/bin/env bash
# Usage: bash verify-browser.sh (no arguments).
# Build the browser fixtures and run the shared offline Playwright oracle.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "Usage: verify-browser.sh" >&2
  echo "Error: unaccounted argument(s): $*" >&2
  exit 1
fi

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
id_root="$(cd "$script_dir/../.." && pwd)"
if ! (cd "$id_root/e2e" && node -e 'require("playwright")' >/dev/null 2>&1); then
  echo "verify-browser: install pkgs/id/e2e dependencies first with bun install --frozen-lockfile" >&2
  exit 1
fi
out="$(mktemp -d "${TMPDIR:-/tmp}/roc-kit-browser.XXXXXXXX")"
# Field Notes is the app `roc-kit new` generates; make a fresh one, inside
# examples/ like scripts/roc-kit-hosts-test.sh, so its relative paths resolve.
workspace="$(mktemp -d "$id_root/examples/roc-kit-browser.XXXXXXXX")"
trap 'rm -rf -- "$out" "$workspace"' EXIT

python3 "$id_root/scripts/roc-kit.py" new "$workspace/field-notes"
python3 "$id_root/scripts/roc-kit.py" build "$workspace/field-notes" --target web --output "$out/field-notes.html"
python3 "$id_root/scripts/roc-kit.py" build "$id_root/apps/bill-split" --target web --output "$out/bill-split.html"
python3 "$id_root/scripts/roc-kit.py" build "$id_root/apps/recipe-scaler" --target web --output "$out/recipe-scaler.html"
python3 "$id_root/scripts/roc-kit.py" build "$script_dir" --target web --output "$out/stitch-row-counter.html"

cd "$id_root/e2e"
node "$id_root/scripts/test_roc_kit_web.mjs" \
  "$out/field-notes.html" \
  "$out/bill-split.html" \
  "$out/recipe-scaler.html" \
  "$out/stitch-row-counter.html"
