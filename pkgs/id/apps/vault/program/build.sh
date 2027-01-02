#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=vault.wasm
wasm-opt -Os --all-features vault.wasm -o vault.wasm.opt
mv vault.wasm.opt vault.wasm
wasm-tools strip vault.wasm -o vault.wasm.s
mv vault.wasm.s vault.wasm
wasm-tools validate vault.wasm
echo "Built vault.wasm (import-free Roc world module)"
