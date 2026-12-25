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
"$ROC" build main.roc --target=wasm32 --wasm-memory=10485760 --output=password-entropy-web.wasm
$WASM_OPT -Os --all-features password-entropy-web.wasm -o password-entropy-web.wasm.opt
mv password-entropy-web.wasm.opt password-entropy-web.wasm
$WASM_TOOLS strip password-entropy-web.wasm -o password-entropy-web.wasm.stripped
mv password-entropy-web.wasm.stripped password-entropy-web.wasm
$WASM_TOOLS validate password-entropy-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget password-entropy password-entropy-web.wasm
