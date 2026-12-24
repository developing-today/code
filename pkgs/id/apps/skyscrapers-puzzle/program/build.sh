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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=skyscrapers-puzzle.wasm
$WASM_OPT -Os --all-features skyscrapers-puzzle.wasm -o skyscrapers-puzzle.wasm.opt
mv skyscrapers-puzzle.wasm.opt skyscrapers-puzzle.wasm
$WASM_TOOLS strip skyscrapers-puzzle.wasm -o skyscrapers-puzzle.wasm.stripped
mv skyscrapers-puzzle.wasm.stripped skyscrapers-puzzle.wasm
$WASM_TOOLS validate skyscrapers-puzzle.wasm
echo "Built skyscrapers-puzzle.wasm"
