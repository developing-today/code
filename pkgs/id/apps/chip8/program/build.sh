#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
# Reserve one more 64 KiB page for static data within the same 129 pages.
# The default 8 MiB stack leaves only one page for the linked app and host.
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --wasm-stack-size=8323072 --output=chip8.wasm
$WASM_OPT -Os --all-features chip8.wasm -o chip8.wasm.opt
mv chip8.wasm.opt chip8.wasm
$WASM_TOOLS strip chip8.wasm -o chip8.wasm.stripped
mv chip8.wasm.stripped chip8.wasm
$WASM_TOOLS validate chip8.wasm
echo "Built chip8.wasm"
