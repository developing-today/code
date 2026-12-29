#!/usr/bin/env bash
# Usage: build.sh accepts no arguments.
set -euo pipefail
if [[ $# -ne 0 ]]; then
  echo "Usage: build.sh" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=wireworld-lab.wasm
$WASM_OPT -Os --all-features wireworld-lab.wasm -o wireworld-lab.wasm.opt
mv wireworld-lab.wasm.opt wireworld-lab.wasm
$WASM_TOOLS strip wireworld-lab.wasm -o wireworld-lab.wasm.stripped
mv wireworld-lab.wasm.stripped wireworld-lab.wasm
$WASM_TOOLS validate wireworld-lab.wasm
echo "Built wireworld-lab.wasm"
