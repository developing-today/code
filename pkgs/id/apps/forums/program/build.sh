#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=forums.wasm
wasm-opt -Os --all-features forums.wasm -o forums.wasm.opt
mv forums.wasm.opt forums.wasm
wasm-tools strip forums.wasm -o forums.wasm.s
mv forums.wasm.s forums.wasm
wasm-tools validate forums.wasm
echo "Built forums.wasm (import-free Roc world module)"
