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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=stunt-bike-trials-web.wasm
$WASM_OPT -Os --all-features stunt-bike-trials-web.wasm -o stunt-bike-trials-web.wasm.opt
mv stunt-bike-trials-web.wasm.opt stunt-bike-trials-web.wasm
$WASM_TOOLS strip stunt-bike-trials-web.wasm -o stunt-bike-trials-web.wasm.stripped
mv stunt-bike-trials-web.wasm.stripped stunt-bike-trials-web.wasm
$WASM_TOOLS validate stunt-bike-trials-web.wasm
echo "Built stunt-bike-trials-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget stunt-bike-trials stunt-bike-trials-web.wasm
