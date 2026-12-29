#!/usr/bin/env bash
# Usage: bash build.sh (no arguments)
set -euo pipefail
if (($# != 0)); then
  printf 'usage: bash build.sh\n' >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=lending.wasm
"${WASM_OPT:-wasm-opt}" -Os --all-features lending.wasm -o lending.wasm.opt
"${WASM_TOOLS:-wasm-tools}" strip lending.wasm.opt -o lending.wasm
rm lending.wasm.opt
"${WASM_TOOLS:-wasm-tools}" validate lending.wasm
echo "Built lending.wasm (roc-world module)"
