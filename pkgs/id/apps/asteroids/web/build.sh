#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build --no-cache main.roc --target=wasm32 --wasm-memory=8454144 --output=asteroids-web.wasm
$WASM_OPT -Os --all-features asteroids-web.wasm -o asteroids-web.wasm.opt
mv asteroids-web.wasm.opt asteroids-web.wasm
$WASM_TOOLS strip asteroids-web.wasm -o asteroids-web.wasm.stripped
mv asteroids-web.wasm.stripped asteroids-web.wasm
$WASM_TOOLS validate asteroids-web.wasm
echo "Built asteroids-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget asteroids asteroids-web.wasm
