#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh

WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"

if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=calc-graph.wasm
"$WASM_OPT" -Os --all-features calc-graph.wasm -o calc-graph.wasm.opt
mv calc-graph.wasm.opt calc-graph.wasm
"$WASM_TOOLS" strip calc-graph.wasm -o calc-graph.wasm.s
mv calc-graph.wasm.s calc-graph.wasm
"$WASM_TOOLS" validate calc-graph.wasm
echo "Built calc-graph.wasm (import-free roc-world module)"
