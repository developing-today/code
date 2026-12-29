#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh

WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"

if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=calc-sci-rpn-web.wasm
"$WASM_OPT" -Os --all-features calc-sci-rpn-web.wasm -o calc-sci-rpn-web.wasm.opt
mv calc-sci-rpn-web.wasm.opt calc-sci-rpn-web.wasm
"$WASM_TOOLS" strip calc-sci-rpn-web.wasm -o calc-sci-rpn-web.wasm.s
mv calc-sci-rpn-web.wasm.s calc-sci-rpn-web.wasm
"$WASM_TOOLS" validate calc-sci-rpn-web.wasm
echo "Built calc-sci-rpn-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget calc-sci-rpn calc-sci-rpn-web.wasm
