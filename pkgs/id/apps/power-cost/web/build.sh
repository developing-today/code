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
# The pinned compiler can generate different guest sizes from a warm cache.
"$ROC" build --no-cache --opt=size main.roc --target=wasm32 --wasm-memory=8454144 --output=power-cost-web.wasm
# Restrict optimizer output to the metered browser profile. Short function
# indices and size optimization keep the existing delivery ceiling.
$WASM_OPT -Os -Oz --reorder-functions --enable-simd --enable-bulk-memory --enable-sign-ext --enable-nontrapping-float-to-int --enable-multivalue --enable-mutable-globals power-cost-web.wasm -o power-cost-web.wasm.opt
mv power-cost-web.wasm.opt power-cost-web.wasm
$WASM_TOOLS strip power-cost-web.wasm -o power-cost-web.wasm.stripped
mv power-cost-web.wasm.stripped power-cost-web.wasm
$WASM_TOOLS validate power-cost-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget power-cost power-cost-web.wasm
