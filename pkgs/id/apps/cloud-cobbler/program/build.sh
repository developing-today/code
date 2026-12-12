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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=cloud-cobbler.wasm
$WASM_OPT -Os --all-features cloud-cobbler.wasm -o cloud-cobbler.wasm.opt
mv cloud-cobbler.wasm.opt cloud-cobbler.wasm
$WASM_TOOLS strip cloud-cobbler.wasm -o cloud-cobbler.wasm.stripped
mv cloud-cobbler.wasm.stripped cloud-cobbler.wasm
$WASM_TOOLS validate cloud-cobbler.wasm
echo "Built cloud-cobbler.wasm"
