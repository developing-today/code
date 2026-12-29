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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=sourdough-hydration-web.wasm
$WASM_OPT -Os --all-features sourdough-hydration-web.wasm -o sourdough-hydration-web.wasm.opt
mv sourdough-hydration-web.wasm.opt sourdough-hydration-web.wasm
$WASM_TOOLS strip sourdough-hydration-web.wasm -o sourdough-hydration-web.wasm.stripped
mv sourdough-hydration-web.wasm.stripped sourdough-hydration-web.wasm
$WASM_TOOLS validate sourdough-hydration-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget sourdough-hydration sourdough-hydration-web.wasm
