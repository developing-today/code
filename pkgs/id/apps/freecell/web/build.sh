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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=freecell-web.wasm
$WASM_OPT -Os --all-features freecell-web.wasm -o freecell-web.wasm.opt
mv freecell-web.wasm.opt freecell-web.wasm
$WASM_TOOLS strip freecell-web.wasm -o freecell-web.wasm.stripped
mv freecell-web.wasm.stripped freecell-web.wasm
$WASM_TOOLS validate freecell-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget freecell freecell-web.wasm
