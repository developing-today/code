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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=recipe-scaler-web.wasm
$WASM_OPT -Os --all-features recipe-scaler-web.wasm -o recipe-scaler-web.wasm.opt
mv recipe-scaler-web.wasm.opt recipe-scaler-web.wasm
$WASM_TOOLS strip recipe-scaler-web.wasm -o recipe-scaler-web.wasm.stripped
mv recipe-scaler-web.wasm.stripped recipe-scaler-web.wasm
$WASM_TOOLS validate recipe-scaler-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget recipe-scaler recipe-scaler-web.wasm
