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
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=tunnel-digger-web.wasm
$WASM_OPT -Os --all-features tunnel-digger-web.wasm -o tunnel-digger-web.wasm.opt
mv tunnel-digger-web.wasm.opt tunnel-digger-web.wasm
$WASM_TOOLS strip tunnel-digger-web.wasm -o tunnel-digger-web.wasm.stripped
mv tunnel-digger-web.wasm.stripped tunnel-digger-web.wasm
$WASM_TOOLS validate tunnel-digger-web.wasm
echo "Built tunnel-digger-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget tunnel-digger tunnel-digger-web.wasm
