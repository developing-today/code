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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=case-slug-convert-web.wasm
$WASM_OPT -Os --all-features case-slug-convert-web.wasm -o case-slug-convert-web.wasm.opt
mv case-slug-convert-web.wasm.opt case-slug-convert-web.wasm
$WASM_TOOLS strip case-slug-convert-web.wasm -o case-slug-convert-web.wasm.stripped
mv case-slug-convert-web.wasm.stripped case-slug-convert-web.wasm
$WASM_TOOLS validate case-slug-convert-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget case-slug-convert case-slug-convert-web.wasm
