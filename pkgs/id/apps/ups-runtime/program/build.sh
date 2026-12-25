#!/usr/bin/env bash
# Usage: build.sh takes no arguments.
if [[ $# -ne 0 ]]; then
  echo "Usage: build.sh" >&2
  exit 2
fi
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=ups-runtime.wasm
$WASM_OPT -Os --all-features ups-runtime.wasm -o ups-runtime.wasm.opt
mv ups-runtime.wasm.opt ups-runtime.wasm
$WASM_TOOLS strip ups-runtime.wasm -o ups-runtime.wasm.stripped
mv ups-runtime.wasm.stripped ups-runtime.wasm
$WASM_TOOLS validate ups-runtime.wasm
