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

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=bookmarks-web.wasm
"$WASM_OPT" -Os --all-features bookmarks-web.wasm -o bookmarks-web.wasm.opt
mv bookmarks-web.wasm.opt bookmarks-web.wasm
"$WASM_TOOLS" strip bookmarks-web.wasm -o bookmarks-web.wasm.s
mv bookmarks-web.wasm.s bookmarks-web.wasm
"$WASM_TOOLS" validate bookmarks-web.wasm
echo "Built bookmarks-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget bookmarks bookmarks-web.wasm
