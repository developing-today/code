#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=jira-web.wasm
wasm-opt -Os --all-features jira-web.wasm -o jira-web.wasm.opt
mv jira-web.wasm.opt jira-web.wasm
wasm-tools strip jira-web.wasm -o jira-web.wasm.s
mv jira-web.wasm.s jira-web.wasm
wasm-tools validate jira-web.wasm
echo "Built jira-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget jira jira-web.wasm
