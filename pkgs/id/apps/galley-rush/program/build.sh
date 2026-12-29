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
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=galley-rush.wasm
wasm-opt -Os --all-features galley-rush.wasm -o galley-rush.wasm.opt
mv galley-rush.wasm.opt galley-rush.wasm
wasm-tools strip galley-rush.wasm -o galley-rush.wasm.stripped
mv galley-rush.wasm.stripped galley-rush.wasm
wasm-tools validate galley-rush.wasm
echo "Built galley-rush.wasm (import-free Roc world module)"
