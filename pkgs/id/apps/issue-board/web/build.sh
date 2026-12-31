#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=issue-board-web.wasm
wasm-opt -Os --all-features issue-board-web.wasm -o issue-board-web.wasm.opt
mv issue-board-web.wasm.opt issue-board-web.wasm
wasm-tools strip issue-board-web.wasm -o issue-board-web.wasm.s
mv issue-board-web.wasm.s issue-board-web.wasm
wasm-tools validate issue-board-web.wasm
echo "Built issue-board-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget issue-board issue-board-web.wasm
