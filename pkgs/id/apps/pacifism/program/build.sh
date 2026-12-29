#!/usr/bin/env bash
# Usage: build.sh takes no arguments.
set -euo pipefail
if (($#)); then
  echo "Unexpected argument $1" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
bash ../../../packages/id-sprites/ensure-gallery.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=10485760 --output=pacifism.wasm
$WASM_OPT -Os --all-features pacifism.wasm -o pacifism.wasm.opt
mv pacifism.wasm.opt pacifism.wasm
$WASM_TOOLS strip pacifism.wasm -o pacifism.wasm.stripped
mv pacifism.wasm.stripped pacifism.wasm
$WASM_TOOLS validate pacifism.wasm
echo "Built pacifism.wasm"
