#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=notebook.wasm
wasm-opt -Os --all-features notebook.wasm -o notebook.wasm.opt
mv notebook.wasm.opt notebook.wasm
wasm-tools strip notebook.wasm -o notebook.wasm.s
mv notebook.wasm.s notebook.wasm
wasm-tools validate notebook.wasm
echo "Built notebook.wasm (import-free roc-world module)"
