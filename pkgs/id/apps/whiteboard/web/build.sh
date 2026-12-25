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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=whiteboard-web.wasm
$WASM_OPT -Os --all-features whiteboard-web.wasm -o whiteboard-web.wasm.opt
mv whiteboard-web.wasm.opt whiteboard-web.wasm
$WASM_TOOLS strip whiteboard-web.wasm -o whiteboard-web.wasm.stripped
mv whiteboard-web.wasm.stripped whiteboard-web.wasm
$WASM_TOOLS validate whiteboard-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget whiteboard whiteboard-web.wasm
