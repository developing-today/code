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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=cloud-cobbler-web.wasm
$WASM_OPT -Os --all-features cloud-cobbler-web.wasm -o cloud-cobbler-web.wasm.opt
mv cloud-cobbler-web.wasm.opt cloud-cobbler-web.wasm
$WASM_TOOLS strip cloud-cobbler-web.wasm -o cloud-cobbler-web.wasm.stripped
mv cloud-cobbler-web.wasm.stripped cloud-cobbler-web.wasm
$WASM_TOOLS validate cloud-cobbler-web.wasm
echo "Built cloud-cobbler-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget cloud-cobbler cloud-cobbler-web.wasm
