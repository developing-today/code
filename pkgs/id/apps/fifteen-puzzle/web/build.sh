#!/usr/bin/env bash
# Usage: build.sh takes no arguments.
set -euo pipefail
if (( $# )); then
  printf 'Unexpected argument: %s\n' "$1" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build --no-cache main.roc --target=wasm32 --wasm-memory=8454144 --output=fifteen-puzzle-web.wasm
# Keep optimizations inside the player’s metered instruction profile.
"$WASM_OPT" -Os -Oz --reorder-functions --enable-simd --enable-bulk-memory --enable-sign-ext \
  --enable-nontrapping-float-to-int --enable-multivalue --enable-mutable-globals \
  fifteen-puzzle-web.wasm -o fifteen-puzzle-web.wasm.opt
mv fifteen-puzzle-web.wasm.opt fifteen-puzzle-web.wasm
$WASM_TOOLS strip fifteen-puzzle-web.wasm -o fifteen-puzzle-web.wasm.stripped
mv fifteen-puzzle-web.wasm.stripped fifteen-puzzle-web.wasm
$WASM_TOOLS validate fifteen-puzzle-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget fifteen-puzzle fifteen-puzzle-web.wasm
