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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=hex-minesweeper-web.wasm
$WASM_OPT -Os --all-features hex-minesweeper-web.wasm -o hex-minesweeper-web.wasm.opt
mv hex-minesweeper-web.wasm.opt hex-minesweeper-web.wasm
$WASM_TOOLS strip hex-minesweeper-web.wasm -o hex-minesweeper-web.wasm.stripped
mv hex-minesweeper-web.wasm.stripped hex-minesweeper-web.wasm
$WASM_TOOLS validate hex-minesweeper-web.wasm
echo "Built hex-minesweeper-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget hex-minesweeper hex-minesweeper-web.wasm
