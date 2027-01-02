#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=vault-web.wasm
wasm-opt -Os --all-features vault-web.wasm -o vault-web.wasm.opt
mv vault-web.wasm.opt vault-web.wasm
wasm-tools strip vault-web.wasm -o vault-web.wasm.s
mv vault-web.wasm.s vault-web.wasm
wasm-tools validate vault-web.wasm
echo "Built vault-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget vault vault-web.wasm
