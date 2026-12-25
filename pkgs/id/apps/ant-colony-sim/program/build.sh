#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=ant-colony-sim.wasm
$WASM_OPT -Os --all-features ant-colony-sim.wasm -o ant-colony-sim.wasm.opt
mv ant-colony-sim.wasm.opt ant-colony-sim.wasm
$WASM_TOOLS strip ant-colony-sim.wasm -o ant-colony-sim.wasm.stripped
mv ant-colony-sim.wasm.stripped ant-colony-sim.wasm
$WASM_TOOLS validate ant-colony-sim.wasm
echo "Built ant-colony-sim.wasm"
