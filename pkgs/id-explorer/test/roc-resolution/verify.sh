#!/usr/bin/env bash
# Opt-in private integration only. No app manifest or staged release changes.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
source ../id/examples/roc-toolchain.sh
source ../id/examples/wasm-size-budget.sh
if [[ ! -f ../id/examples/roc-web-wasm/targets/wasm32/host.wasm ]]; then
  bash ../id/examples/roc-web-wasm/build-host.sh
fi
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
build_guest() {
  local source_dir=$1 output=$2
  (
    cd "$source_dir"
    "$ID_ROC_BIN" build main.roc --target=wasm32 --wasm-memory=8454144 --output="$stage/raw.wasm"
  )
  "${WASM_OPT:-wasm-opt}" -Os --all-features "$stage/raw.wasm" -o "$stage/optimized.wasm"
  "${WASM_TOOLS:-wasm-tools}" strip "$stage/optimized.wasm" -o "$output"
  "${WASM_TOOLS:-wasm-tools}" validate "$output"
  wasm_size_budget trio-drop "$output"
}
build_guest ../id/apps/trio-drop/web "$stage/upstream.wasm"
build_guest test/roc-resolution "$stage/opening.wasm"
export ID_PRIVATE_TRIO_BASE="$stage/upstream.wasm"
export ID_PRIVATE_TRIO_WASM="$stage/opening.wasm"
export ID_PRIVATE_TRIO_REVISION
ID_PRIVATE_TRIO_REVISION=$(git rev-parse HEAD)
files=(test/namespace-play-browser.mjs test/namespace-play-roc.mjs)
if [[ -f src/takedown-intake.mjs ]]; then
  files+=(test/namespace-play-intake.mjs)
fi
node --test --test-reporter=spec "${files[@]}"
