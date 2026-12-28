#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
# The pinned compiler emits a larger module when lowering these sources
# without prior type checking (#32521). Stage the checked modules once
# in an empty app-local cache, independent of shard order and other apps.
cache="$(mktemp -d)"
trap 'rm -rf -- "$cache"' EXIT
export XDG_CACHE_HOME="$cache"
"$ROC" check main.roc
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=mastermind-web.wasm
$WASM_OPT -Os --all-features mastermind-web.wasm -o mastermind-web.wasm.opt
mv mastermind-web.wasm.opt mastermind-web.wasm
$WASM_TOOLS strip mastermind-web.wasm -o mastermind-web.wasm.stripped
mv mastermind-web.wasm.stripped mastermind-web.wasm
$WASM_TOOLS validate mastermind-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget mastermind mastermind-web.wasm
