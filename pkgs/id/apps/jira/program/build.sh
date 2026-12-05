#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=jira.wasm
wasm-opt -Os --all-features jira.wasm -o jira.wasm.opt
mv jira.wasm.opt jira.wasm
wasm-tools strip jira.wasm -o jira.wasm.s
mv jira.wasm.s jira.wasm
wasm-tools validate jira.wasm
echo "Built jira.wasm (import-free Roc world module)"
