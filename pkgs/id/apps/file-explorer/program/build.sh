#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=file-explorer.wasm
wasm-opt -Os --all-features file-explorer.wasm -o file-explorer.wasm.opt
mv file-explorer.wasm.opt file-explorer.wasm
wasm-tools strip file-explorer.wasm -o file-explorer.wasm.s
mv file-explorer.wasm.s file-explorer.wasm
wasm-tools validate file-explorer.wasm
echo "Built file-explorer.wasm (import-free roc-world module)"
