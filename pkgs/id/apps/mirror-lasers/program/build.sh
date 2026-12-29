#!/usr/bin/env bash
# Argument contract: build.sh accepts no arguments; reject extras before any
# toolchain, subprocess, or file operation.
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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=mirror-lasers.wasm
"$WASM_OPT" -Os --all-features mirror-lasers.wasm -o mirror-lasers.wasm.opt
mv mirror-lasers.wasm.opt mirror-lasers.wasm
"$WASM_TOOLS" strip mirror-lasers.wasm -o mirror-lasers.wasm.stripped
mv mirror-lasers.wasm.stripped mirror-lasers.wasm
"$WASM_TOOLS" validate mirror-lasers.wasm
echo "Built mirror-lasers.wasm"
