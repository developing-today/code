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
# The pinned 2026-12-31 linker needs 8,454,540 bytes in the web guest
# (release 53314062361 shard 4); add a single page above the default.
"$ROC" build main.roc --target=wasm32 --wasm-memory=8519680 --output=falling-sand-lab-web.wasm
$WASM_OPT -Os --all-features falling-sand-lab-web.wasm -o falling-sand-lab-web.wasm.opt
mv falling-sand-lab-web.wasm.opt falling-sand-lab-web.wasm
$WASM_TOOLS strip falling-sand-lab-web.wasm -o falling-sand-lab-web.wasm.stripped
mv falling-sand-lab-web.wasm.stripped falling-sand-lab-web.wasm
$WASM_TOOLS validate falling-sand-lab-web.wasm
echo "Built falling-sand-lab-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget falling-sand-lab falling-sand-lab-web.wasm
