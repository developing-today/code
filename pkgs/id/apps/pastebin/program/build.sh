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

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=pastebin.wasm
"$WASM_OPT" -Os --all-features pastebin.wasm -o pastebin.wasm.opt
mv pastebin.wasm.opt pastebin.wasm
"$WASM_TOOLS" strip pastebin.wasm -o pastebin.wasm.s
mv pastebin.wasm.s pastebin.wasm
"$WASM_TOOLS" validate pastebin.wasm
echo "Built pastebin.wasm (import-free roc-world module)"
