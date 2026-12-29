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
"$ROC" build --no-cache main.roc --target=wasm32 --wasm-memory=8454144 --output=connect-four-web.wasm
# Size optimization with all proposals enabled can introduce GC types
# and tail calls outside the metered player profile. Keep the compiler's
# numeric and memory operations within the existing 400 KiB budget.
"$WASM_OPT" -Oz --enable-simd --enable-bulk-memory --enable-sign-ext \
  --enable-nontrapping-float-to-int --enable-multivalue --enable-mutable-globals \
  connect-four-web.wasm -o connect-four-web.wasm.opt
mv connect-four-web.wasm.opt connect-four-web.wasm
$WASM_TOOLS strip connect-four-web.wasm -o connect-four-web.wasm.stripped
mv connect-four-web.wasm.stripped connect-four-web.wasm
$WASM_TOOLS validate connect-four-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget connect-four connect-four-web.wasm
