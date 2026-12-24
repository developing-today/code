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
if [[ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=yarn-yardage-scaler.wasm
"$WASM_OPT" -Os --all-features yarn-yardage-scaler.wasm -o yarn-yardage-scaler.wasm.opt
mv yarn-yardage-scaler.wasm.opt yarn-yardage-scaler.wasm
"$WASM_TOOLS" strip yarn-yardage-scaler.wasm -o yarn-yardage-scaler.wasm.stripped
mv yarn-yardage-scaler.wasm.stripped yarn-yardage-scaler.wasm
"$WASM_TOOLS" validate yarn-yardage-scaler.wasm
