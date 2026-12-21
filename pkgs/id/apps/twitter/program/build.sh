#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=twitter.wasm
wasm-opt -Os --all-features twitter.wasm -o twitter.wasm.opt
mv twitter.wasm.opt twitter.wasm
wasm-tools strip twitter.wasm -o twitter.wasm.s
mv twitter.wasm.s twitter.wasm
wasm-tools validate twitter.wasm
echo "Built twitter.wasm (import-free Roc world module)"
