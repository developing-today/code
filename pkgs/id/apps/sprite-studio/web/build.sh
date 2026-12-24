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
bash ../../../packages/id-sprites/ensure-gallery.sh
platform=../../../examples/roc-web-wasm
out=sprite-studio-web.wasm
if [[ ! -f "$platform/targets/wasm32/host.wasm" ]]; then
  (cd "$platform" && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=10485760 --output="$out"
"${WASM_OPT:-wasm-opt}" -Os --all-features "$out" -o "$out.opt"
"${WASM_TOOLS:-wasm-tools}" strip "$out.opt" -o "$out"
rm "$out.opt"
"${WASM_TOOLS:-wasm-tools}" validate "$out"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget sprite-studio sprite-studio-web.wasm
