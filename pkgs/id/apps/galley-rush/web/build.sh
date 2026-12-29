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
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=galley-rush-web.wasm
wasm-opt -Os --all-features galley-rush-web.wasm -o galley-rush-web.wasm.opt
mv galley-rush-web.wasm.opt galley-rush-web.wasm
wasm-tools strip galley-rush-web.wasm -o galley-rush-web.wasm.stripped
mv galley-rush-web.wasm.stripped galley-rush-web.wasm
wasm-tools validate galley-rush-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget galley-rush galley-rush-web.wasm
