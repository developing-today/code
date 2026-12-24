#!/usr/bin/env bash
# Usage: build.sh takes no arguments.
if [[ $# -ne 0 ]]; then
  echo "Usage: build.sh" >&2
  exit 2
fi
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=trio-drop-web.wasm
$WASM_OPT -Os --all-features trio-drop-web.wasm -o trio-drop-web.wasm.opt
mv trio-drop-web.wasm.opt trio-drop-web.wasm
$WASM_TOOLS strip trio-drop-web.wasm -o trio-drop-web.wasm.stripped
mv trio-drop-web.wasm.stripped trio-drop-web.wasm
$WASM_TOOLS validate trio-drop-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget trio-drop trio-drop-web.wasm
