#!/usr/bin/env bash
# Usage: bash build.sh (no arguments). Build the browser adapter with the pinned Roc toolchain.
set -euo pipefail
if (($#)); then
  echo "usage: bash build.sh" >&2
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

out=basalt-borough-web.wasm
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output="$out"
"$WASM_OPT" -Os --all-features "$out" -o "$out.opt"
"$WASM_TOOLS" strip "$out.opt" -o "$out"
rm -f "$out.opt"
"$WASM_TOOLS" validate "$out"
echo "Built $out"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget basalt-borough basalt-borough-web.wasm
