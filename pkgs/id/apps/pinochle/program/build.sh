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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=pinochle.wasm
$WASM_OPT -Os --all-features pinochle.wasm -o pinochle.wasm.opt
mv pinochle.wasm.opt pinochle.wasm
$WASM_TOOLS strip pinochle.wasm -o pinochle.wasm.stripped
mv pinochle.wasm.stripped pinochle.wasm
$WASM_TOOLS validate pinochle.wasm
