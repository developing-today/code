#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=notion.wasm
wasm-opt -Os --all-features notion.wasm -o notion.wasm.opt
mv notion.wasm.opt notion.wasm
wasm-tools strip notion.wasm -o notion.wasm.s
mv notion.wasm.s notion.wasm
wasm-tools validate notion.wasm
echo "Built notion.wasm (import-free Roc world module)"
