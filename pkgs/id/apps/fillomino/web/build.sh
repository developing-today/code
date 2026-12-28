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
# Build this guest independently of any previous Roc cache entries.
"$ROC" build --no-cache --opt=size main.roc --target=wasm32 --wasm-memory=8454144 --output=fillomino-web.wasm
"$WASM_OPT" -Os -Oz --reorder-functions --all-features fillomino-web.wasm -o fillomino-web.wasm.opt
mv fillomino-web.wasm.opt fillomino-web.wasm
$WASM_TOOLS strip fillomino-web.wasm -o fillomino-web.wasm.stripped
mv fillomino-web.wasm.stripped fillomino-web.wasm
$WASM_TOOLS validate fillomino-web.wasm
echo "Built fillomino-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget fillomino fillomino-web.wasm
