#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=obsidian-web.wasm
wasm-opt -Os --all-features obsidian-web.wasm -o obsidian-web.wasm.opt
mv obsidian-web.wasm.opt obsidian-web.wasm
wasm-tools strip obsidian-web.wasm -o obsidian-web.wasm.s
mv obsidian-web.wasm.s obsidian-web.wasm
wasm-tools validate obsidian-web.wasm
echo "Built obsidian-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget obsidian obsidian-web.wasm
