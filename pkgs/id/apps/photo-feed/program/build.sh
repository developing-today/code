#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=photo-feed.wasm
wasm-opt -Os --all-features photo-feed.wasm -o photo-feed.wasm.opt
mv photo-feed.wasm.opt photo-feed.wasm
wasm-tools strip photo-feed.wasm -o photo-feed.wasm.s
mv photo-feed.wasm.s photo-feed.wasm
wasm-tools validate photo-feed.wasm
echo "Built photo-feed.wasm (import-free Roc world module)"
