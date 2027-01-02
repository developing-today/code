#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=photo-feed-web.wasm
wasm-opt -Os --all-features photo-feed-web.wasm -o photo-feed-web.wasm.opt
mv photo-feed-web.wasm.opt photo-feed-web.wasm
wasm-tools strip photo-feed-web.wasm -o photo-feed-web.wasm.s
mv photo-feed-web.wasm.s photo-feed-web.wasm
wasm-tools validate photo-feed-web.wasm
echo "Built photo-feed-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget photo-feed photo-feed-web.wasm
