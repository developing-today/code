#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=graph-explorer.wasm
wasm-opt -Os --all-features graph-explorer.wasm -o graph-explorer.wasm.opt
mv graph-explorer.wasm.opt graph-explorer.wasm
wasm-tools strip graph-explorer.wasm -o graph-explorer.wasm.s
mv graph-explorer.wasm.s graph-explorer.wasm
wasm-tools validate graph-explorer.wasm
echo "Built graph-explorer.wasm (import-free roc-world module)"
