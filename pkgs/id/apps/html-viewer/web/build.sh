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

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=html-viewer-web.wasm
"$WASM_OPT" -Os --all-features html-viewer-web.wasm -o html-viewer-web.wasm.opt
mv html-viewer-web.wasm.opt html-viewer-web.wasm
"$WASM_TOOLS" strip html-viewer-web.wasm -o html-viewer-web.wasm.s
mv html-viewer-web.wasm.s html-viewer-web.wasm
"$WASM_TOOLS" validate html-viewer-web.wasm
echo "Built html-viewer-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget html-viewer html-viewer-web.wasm
