#!/usr/bin/env bash
# Usage: bash build.sh (no arguments)
set -euo pipefail
if (($# != 0)); then
  printf 'usage: bash build.sh\n' >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=lending-web.wasm
"${WASM_OPT:-wasm-opt}" -Os --all-features lending-web.wasm -o lending-web.wasm.opt
mv lending-web.wasm.opt lending-web.wasm
"${WASM_TOOLS:-wasm-tools}" strip lending-web.wasm -o lending-web.wasm.stripped
mv lending-web.wasm.stripped lending-web.wasm
"${WASM_TOOLS:-wasm-tools}" validate lending-web.wasm
echo "Built lending-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget lending lending-web.wasm
