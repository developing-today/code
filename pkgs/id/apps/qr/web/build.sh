#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh

WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"

if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi

# Reserve one more 64 KiB page for static data within the same 129 pages.
# The default 8 MiB stack leaves only one page for the linked app and host.
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --wasm-stack-size=8323072 --output=qr-web.wasm
"$WASM_OPT" -Os --all-features qr-web.wasm -o qr-web.wasm.opt
mv qr-web.wasm.opt qr-web.wasm
"$WASM_TOOLS" strip qr-web.wasm -o qr-web.wasm.s
mv qr-web.wasm.s qr-web.wasm
"$WASM_TOOLS" validate qr-web.wasm
echo "Built qr-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget qr qr-web.wasm
