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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=pastebin-snippet-web.wasm
$WASM_OPT -Os --all-features pastebin-snippet-web.wasm -o pastebin-snippet-web.wasm.opt
mv pastebin-snippet-web.wasm.opt pastebin-snippet-web.wasm
$WASM_TOOLS strip pastebin-snippet-web.wasm -o pastebin-snippet-web.wasm.stripped
mv pastebin-snippet-web.wasm.stripped pastebin-snippet-web.wasm
$WASM_TOOLS validate pastebin-snippet-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget pastebin-snippet pastebin-snippet-web.wasm
