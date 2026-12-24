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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=dipole-antenna-web.wasm
$WASM_OPT -Os --all-features dipole-antenna-web.wasm -o dipole-antenna-web.wasm.opt
mv dipole-antenna-web.wasm.opt dipole-antenna-web.wasm
$WASM_TOOLS strip dipole-antenna-web.wasm -o dipole-antenna-web.wasm.stripped
mv dipole-antenna-web.wasm.stripped dipole-antenna-web.wasm
$WASM_TOOLS validate dipole-antenna-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget dipole-antenna dipole-antenna-web.wasm
