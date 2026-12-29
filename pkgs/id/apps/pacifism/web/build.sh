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
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=10485760 --output=pacifism-web.wasm
$WASM_OPT -Os --all-features pacifism-web.wasm -o pacifism-web.wasm.opt
mv pacifism-web.wasm.opt pacifism-web.wasm
$WASM_TOOLS strip pacifism-web.wasm -o pacifism-web.wasm.stripped
mv pacifism-web.wasm.stripped pacifism-web.wasm
$WASM_TOOLS validate pacifism-web.wasm
echo "Built pacifism-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget pacifism pacifism-web.wasm
