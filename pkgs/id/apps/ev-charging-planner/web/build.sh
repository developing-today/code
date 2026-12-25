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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=ev-charging-planner-web.wasm
$WASM_OPT -Os --all-features ev-charging-planner-web.wasm -o ev-charging-planner-web.wasm.opt
mv ev-charging-planner-web.wasm.opt ev-charging-planner-web.wasm
$WASM_TOOLS strip ev-charging-planner-web.wasm -o ev-charging-planner-web.wasm.stripped
mv ev-charging-planner-web.wasm.stripped ev-charging-planner-web.wasm
$WASM_TOOLS validate ev-charging-planner-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget ev-charging-planner ev-charging-planner-web.wasm
