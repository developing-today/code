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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=ant-colony-sim-web.wasm
$WASM_OPT -Os --all-features ant-colony-sim-web.wasm -o ant-colony-sim-web.wasm.opt
mv ant-colony-sim-web.wasm.opt ant-colony-sim-web.wasm
$WASM_TOOLS strip ant-colony-sim-web.wasm -o ant-colony-sim-web.wasm.stripped
mv ant-colony-sim-web.wasm.stripped ant-colony-sim-web.wasm
$WASM_TOOLS validate ant-colony-sim-web.wasm
echo "Built ant-colony-sim-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget ant-colony-sim ant-colony-sim-web.wasm
