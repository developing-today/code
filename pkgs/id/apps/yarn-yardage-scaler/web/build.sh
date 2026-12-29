#!/usr/bin/env bash
# Usage: build.sh takes no arguments.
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
if [[ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=yarn-yardage-scaler-web.wasm
"$WASM_OPT" -Os --all-features yarn-yardage-scaler-web.wasm -o yarn-yardage-scaler-web.wasm.opt
mv yarn-yardage-scaler-web.wasm.opt yarn-yardage-scaler-web.wasm
"$WASM_TOOLS" strip yarn-yardage-scaler-web.wasm -o yarn-yardage-scaler-web.wasm.stripped
mv yarn-yardage-scaler-web.wasm.stripped yarn-yardage-scaler-web.wasm
"$WASM_TOOLS" validate yarn-yardage-scaler-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget yarn-yardage-scaler yarn-yardage-scaler-web.wasm
