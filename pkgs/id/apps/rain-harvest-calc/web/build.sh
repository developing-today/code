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
# Isolate compile state from the shard and populate the cache consistently
# before lowering. The pinned Roc optimizer otherwise emits different sizes
# depending on prior work in this app or its shared packages.
cache="$(mktemp -d)"
trap 'rm -rf -- "$cache"' EXIT
export XDG_CACHE_HOME="$cache"
"$ROC" check main.roc
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=rain-harvest-calc-web.wasm
# Favor download size for this calculator; retain the existing strict cap.
$WASM_OPT -Oz --all-features rain-harvest-calc-web.wasm -o rain-harvest-calc-web.wasm.opt
mv rain-harvest-calc-web.wasm.opt rain-harvest-calc-web.wasm
$WASM_TOOLS strip rain-harvest-calc-web.wasm -o rain-harvest-calc-web.wasm.stripped
mv rain-harvest-calc-web.wasm.stripped rain-harvest-calc-web.wasm
$WASM_TOOLS validate rain-harvest-calc-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget rain-harvest-calc rain-harvest-calc-web.wasm
