#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
# Reserve one more 64 KiB page for static data within the same 129 pages.
# The default 8 MiB stack leaves only one page for the linked app and host.
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --wasm-stack-size=8323072 --output=chip8-web.wasm
$WASM_OPT -Os --all-features chip8-web.wasm -o chip8-web.wasm.opt
mv chip8-web.wasm.opt chip8-web.wasm
$WASM_TOOLS strip chip8-web.wasm -o chip8-web.wasm.stripped
mv chip8-web.wasm.stripped chip8-web.wasm
$WASM_TOOLS validate chip8-web.wasm
echo "Built chip8-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget chip8 chip8-web.wasm
