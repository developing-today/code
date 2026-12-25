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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=spider-solitaire-web.wasm
$WASM_OPT -Os --all-features spider-solitaire-web.wasm -o spider-solitaire-web.wasm.opt
mv spider-solitaire-web.wasm.opt spider-solitaire-web.wasm
$WASM_TOOLS strip spider-solitaire-web.wasm -o spider-solitaire-web.wasm.stripped
mv spider-solitaire-web.wasm.stripped spider-solitaire-web.wasm
$WASM_TOOLS validate spider-solitaire-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget spider-solitaire spider-solitaire-web.wasm
