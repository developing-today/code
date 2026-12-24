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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=canasta-web.wasm
$WASM_OPT -Os --all-features canasta-web.wasm -o canasta-web.wasm.opt
mv canasta-web.wasm.opt canasta-web.wasm
$WASM_TOOLS strip canasta-web.wasm -o canasta-web.wasm.stripped
mv canasta-web.wasm.stripped canasta-web.wasm
$WASM_TOOLS validate canasta-web.wasm
echo "Built canasta-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget canasta canasta-web.wasm
