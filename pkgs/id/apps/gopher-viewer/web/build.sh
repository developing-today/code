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

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=gopher-viewer-web.wasm
"$WASM_OPT" -Os --all-features gopher-viewer-web.wasm -o gopher-viewer-web.wasm.opt
mv gopher-viewer-web.wasm.opt gopher-viewer-web.wasm
"$WASM_TOOLS" strip gopher-viewer-web.wasm -o gopher-viewer-web.wasm.s
mv gopher-viewer-web.wasm.s gopher-viewer-web.wasm
"$WASM_TOOLS" validate gopher-viewer-web.wasm
echo "Built gopher-viewer-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget gopher-viewer gopher-viewer-web.wasm
