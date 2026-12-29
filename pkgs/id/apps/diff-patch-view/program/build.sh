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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=diff-patch-view.wasm
$WASM_OPT -Os --all-features diff-patch-view.wasm -o diff-patch-view.wasm.opt
mv diff-patch-view.wasm.opt diff-patch-view.wasm
$WASM_TOOLS strip diff-patch-view.wasm -o diff-patch-view.wasm.stripped
mv diff-patch-view.wasm.stripped diff-patch-view.wasm
$WASM_TOOLS validate diff-patch-view.wasm
