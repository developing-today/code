#!/usr/bin/env bash
# Usage: bash build.sh (no arguments)
set -euo pipefail
if (($# != 0)); then
  printf 'usage: bash build.sh\n' >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=study-web.wasm
"$WASM_OPT" -Os --all-features study-web.wasm -o study-web.wasm.opt
mv study-web.wasm.opt study-web.wasm
"$WASM_TOOLS" strip study-web.wasm -o study-web.wasm.s
mv study-web.wasm.s study-web.wasm
"$WASM_TOOLS" validate study-web.wasm
echo "Built study-web.wasm (standalone roc-web-wasm module)"
