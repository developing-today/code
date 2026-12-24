#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=sticky-didit-web.wasm
wasm-opt -Os --all-features sticky-didit-web.wasm -o sticky-didit-web.wasm.opt
mv sticky-didit-web.wasm.opt sticky-didit-web.wasm
wasm-tools strip sticky-didit-web.wasm -o sticky-didit-web.wasm.s
mv sticky-didit-web.wasm.s sticky-didit-web.wasm
wasm-tools validate sticky-didit-web.wasm
echo "Built sticky-didit-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget sticky-didit sticky-didit-web.wasm
