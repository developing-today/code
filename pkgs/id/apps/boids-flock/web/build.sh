#!/usr/bin/env bash
# Usage: build.sh accepts no arguments.
set -euo pipefail
if [[ $# -ne 0 ]]; then
  echo "Usage: build.sh" >&2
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
"$ROC" build --no-cache --opt=size main.roc --target=wasm32 --wasm-memory=8454144 --output=boids-flock-web.wasm
# Avoid introducing proposals outside the metered player's feature set.
"$WASM_OPT" -Os -Oz --reorder-functions --enable-simd --enable-bulk-memory --enable-sign-ext \
  --enable-nontrapping-float-to-int --enable-multivalue --enable-mutable-globals \
  boids-flock-web.wasm -o boids-flock-web.wasm.opt
mv boids-flock-web.wasm.opt boids-flock-web.wasm
$WASM_TOOLS strip boids-flock-web.wasm -o boids-flock-web.wasm.stripped
mv boids-flock-web.wasm.stripped boids-flock-web.wasm
$WASM_TOOLS validate boids-flock-web.wasm
echo "Built boids-flock-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget boids-flock boids-flock-web.wasm
