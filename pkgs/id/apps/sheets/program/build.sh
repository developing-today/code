#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=sheets.wasm
wasm-opt -Os --all-features sheets.wasm -o sheets.wasm.opt
mv sheets.wasm.opt sheets.wasm
wasm-tools strip sheets.wasm -o sheets.wasm.s
mv sheets.wasm.s sheets.wasm
wasm-tools validate sheets.wasm
echo "Built sheets.wasm (import-free roc-world module)"
