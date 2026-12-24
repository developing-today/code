#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh

WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"

if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=liars-dice-web.wasm
"$WASM_OPT" -Os --all-features liars-dice-web.wasm -o liars-dice-web.wasm.opt
mv liars-dice-web.wasm.opt liars-dice-web.wasm
"$WASM_TOOLS" strip liars-dice-web.wasm -o liars-dice-web.wasm.s
mv liars-dice-web.wasm.s liars-dice-web.wasm
"$WASM_TOOLS" validate liars-dice-web.wasm
echo "Built liars-dice-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget liars-dice liars-dice-web.wasm
