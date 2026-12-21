#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=sketch.wasm
wasm-opt -Os --all-features sketch.wasm -o sketch.wasm.opt
mv sketch.wasm.opt sketch.wasm
wasm-tools strip sketch.wasm -o sketch.wasm.s
mv sketch.wasm.s sketch.wasm
wasm-tools validate sketch.wasm
echo "Built sketch.wasm (import-free Roc world module)"
