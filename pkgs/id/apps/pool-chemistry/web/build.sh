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
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=pool-chemistry-web.wasm
$WASM_OPT -Os --all-features pool-chemistry-web.wasm -o pool-chemistry-web.wasm.opt
mv pool-chemistry-web.wasm.opt pool-chemistry-web.wasm
$WASM_TOOLS strip pool-chemistry-web.wasm -o pool-chemistry-web.wasm.stripped
mv pool-chemistry-web.wasm.stripped pool-chemistry-web.wasm
$WASM_TOOLS validate pool-chemistry-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget pool-chemistry pool-chemistry-web.wasm
