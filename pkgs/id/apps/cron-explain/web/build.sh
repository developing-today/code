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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=cron-explain-web.wasm
$WASM_OPT -Os --all-features cron-explain-web.wasm -o cron-explain-web.wasm.opt
mv cron-explain-web.wasm.opt cron-explain-web.wasm
$WASM_TOOLS strip cron-explain-web.wasm -o cron-explain-web.wasm.stripped
mv cron-explain-web.wasm.stripped cron-explain-web.wasm
$WASM_TOOLS validate cron-explain-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget cron-explain cron-explain-web.wasm
