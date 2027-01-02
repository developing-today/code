#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=issue-board.wasm
wasm-opt -Os --all-features issue-board.wasm -o issue-board.wasm.opt
mv issue-board.wasm.opt issue-board.wasm
wasm-tools strip issue-board.wasm -o issue-board.wasm.s
mv issue-board.wasm.s issue-board.wasm
wasm-tools validate issue-board.wasm
echo "Built issue-board.wasm (import-free Roc world module)"
