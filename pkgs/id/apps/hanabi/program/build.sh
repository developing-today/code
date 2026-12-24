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

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=hanabi.wasm
"$WASM_OPT" -Os --all-features hanabi.wasm -o hanabi.wasm.opt
mv hanabi.wasm.opt hanabi.wasm
"$WASM_TOOLS" strip hanabi.wasm -o hanabi.wasm.s
mv hanabi.wasm.s hanabi.wasm
"$WASM_TOOLS" validate hanabi.wasm
echo "Built hanabi.wasm (import-free roc-world module)"
