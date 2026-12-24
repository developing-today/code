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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=set-daily-web.wasm
$WASM_OPT -Os --all-features set-daily-web.wasm -o set-daily-web.wasm.opt
mv set-daily-web.wasm.opt set-daily-web.wasm
$WASM_TOOLS strip set-daily-web.wasm -o set-daily-web.wasm.stripped
mv set-daily-web.wasm.stripped set-daily-web.wasm
$WASM_TOOLS validate set-daily-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget set-daily set-daily-web.wasm
