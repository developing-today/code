#!/usr/bin/env bash
# Usage: build.sh takes no arguments.
if [[ $# -ne 0 ]]; then echo "Usage: build.sh" >&2; exit 2; fi
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=ohms-led-divider.wasm
$WASM_OPT -Os --all-features ohms-led-divider.wasm -o ohms-led-divider.wasm.opt
mv ohms-led-divider.wasm.opt ohms-led-divider.wasm
$WASM_TOOLS strip ohms-led-divider.wasm -o ohms-led-divider.wasm.stripped
mv ohms-led-divider.wasm.stripped ohms-led-divider.wasm
$WASM_TOOLS validate ohms-led-divider.wasm
