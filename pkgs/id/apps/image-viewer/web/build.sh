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

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=image-viewer-web.wasm
"$WASM_OPT" -Os --all-features image-viewer-web.wasm -o image-viewer-web.wasm.opt
mv image-viewer-web.wasm.opt image-viewer-web.wasm
"$WASM_TOOLS" strip image-viewer-web.wasm -o image-viewer-web.wasm.s
mv image-viewer-web.wasm.s image-viewer-web.wasm
"$WASM_TOOLS" validate image-viewer-web.wasm
echo "Built image-viewer-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget image-viewer image-viewer-web.wasm
