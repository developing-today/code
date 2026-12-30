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

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=decks-web.wasm
"$WASM_OPT" -Os --all-features decks-web.wasm -o decks-web.wasm.opt
mv decks-web.wasm.opt decks-web.wasm
"$WASM_TOOLS" strip decks-web.wasm -o decks-web.wasm.s
mv decks-web.wasm.s decks-web.wasm
"$WASM_TOOLS" validate decks-web.wasm
echo "Built decks-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget decks decks-web.wasm
