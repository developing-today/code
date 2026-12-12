#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=obsidian.wasm
wasm-opt -Os --all-features obsidian.wasm -o obsidian.wasm.opt
mv obsidian.wasm.opt obsidian.wasm
wasm-tools strip obsidian.wasm -o obsidian.wasm.s
mv obsidian.wasm.s obsidian.wasm
wasm-tools validate obsidian.wasm
echo "Built obsidian.wasm (import-free Roc world module)"
