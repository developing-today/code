#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=phpbb.wasm
wasm-opt -Os --all-features phpbb.wasm -o phpbb.wasm.opt
mv phpbb.wasm.opt phpbb.wasm
wasm-tools strip phpbb.wasm -o phpbb.wasm.s
mv phpbb.wasm.s phpbb.wasm
wasm-tools validate phpbb.wasm
echo "Built phpbb.wasm (import-free Roc world module)"
