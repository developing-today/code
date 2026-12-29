#!/usr/bin/env bash
# Usage: build.sh takes no arguments.
if [[ $# -ne 0 ]]; then
  echo "Usage: build.sh" >&2
  exit 2
fi
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build --no-cache --opt=speed main.roc --target=wasm32 --wasm-memory=8454144 --output=file-explorer-web.wasm
# Size optimization with all proposals enabled can introduce GC types
# and tail calls outside the metered player profile. Keep the compiler's
# numeric and memory operations within the existing 400 KiB budget.
"$WASM_OPT" -Os -Oz --reorder-functions --enable-simd --enable-bulk-memory --enable-sign-ext \
  --enable-nontrapping-float-to-int --enable-multivalue --enable-mutable-globals \
  file-explorer-web.wasm -o file-explorer-web.wasm.opt
mv file-explorer-web.wasm.opt file-explorer-web.wasm
$WASM_TOOLS strip file-explorer-web.wasm -o file-explorer-web.wasm.stripped
mv file-explorer-web.wasm.stripped file-explorer-web.wasm
$WASM_TOOLS validate file-explorer-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget file-explorer file-explorer-web.wasm
