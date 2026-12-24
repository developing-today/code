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

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=pastebin-web.wasm
"$WASM_OPT" -Os --all-features pastebin-web.wasm -o pastebin-web.wasm.opt
mv pastebin-web.wasm.opt pastebin-web.wasm
"$WASM_TOOLS" strip pastebin-web.wasm -o pastebin-web.wasm.s
mv pastebin-web.wasm.s pastebin-web.wasm
"$WASM_TOOLS" validate pastebin-web.wasm
echo "Built pastebin-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget pastebin pastebin-web.wasm
