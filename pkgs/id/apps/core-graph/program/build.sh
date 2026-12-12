#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=core-graph.wasm
wasm-opt -Os --all-features core-graph.wasm -o core-graph.wasm.opt
mv core-graph.wasm.opt core-graph.wasm
wasm-tools strip core-graph.wasm -o core-graph.wasm.s
mv core-graph.wasm.s core-graph.wasm
wasm-tools validate core-graph.wasm
echo "Built core-graph.wasm (import-free Roc world module)"
