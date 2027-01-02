#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=microblog-web.wasm
wasm-opt -Os --all-features microblog-web.wasm -o microblog-web.wasm.opt
mv microblog-web.wasm.opt microblog-web.wasm
wasm-tools strip microblog-web.wasm -o microblog-web.wasm.s
mv microblog-web.wasm.s microblog-web.wasm
wasm-tools validate microblog-web.wasm
echo "Built microblog-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget microblog microblog-web.wasm
