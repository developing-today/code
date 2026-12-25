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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=mastermind.wasm
$WASM_OPT -Os --all-features mastermind.wasm -o mastermind.wasm.opt
mv mastermind.wasm.opt mastermind.wasm
$WASM_TOOLS strip mastermind.wasm -o mastermind.wasm.stripped
mv mastermind.wasm.stripped mastermind.wasm
$WASM_TOOLS validate mastermind.wasm
