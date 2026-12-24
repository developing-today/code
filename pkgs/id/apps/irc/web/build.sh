#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=irc-web.wasm
wasm-opt -Os --all-features irc-web.wasm -o irc-web.wasm.opt
mv irc-web.wasm.opt irc-web.wasm
wasm-tools strip irc-web.wasm -o irc-web.wasm.s
mv irc-web.wasm.s irc-web.wasm
wasm-tools validate irc-web.wasm
echo "Built irc-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget irc irc-web.wasm
