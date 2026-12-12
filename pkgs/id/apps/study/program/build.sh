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
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=study.wasm
"${WASM_OPT:-wasm-opt}" -Os --all-features study.wasm -o study.wasm.opt
"${WASM_TOOLS:-wasm-tools}" strip study.wasm.opt -o study.wasm
rm study.wasm.opt
"${WASM_TOOLS:-wasm-tools}" validate study.wasm
echo "Built study.wasm (roc-world module)"
