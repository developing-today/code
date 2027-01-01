#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh

WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"

if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi

# Reserve one more 64 KiB page for static data within the same 129 pages.
# The default 8 MiB stack leaves only one page for the linked app and host.
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --wasm-stack-size=8323072 --output=qr.wasm
"$WASM_OPT" -Os --all-features qr.wasm -o qr.wasm.opt
mv qr.wasm.opt qr.wasm
"$WASM_TOOLS" strip qr.wasm -o qr.wasm.s
mv qr.wasm.s qr.wasm
"$WASM_TOOLS" validate qr.wasm
echo "Built qr.wasm (import-free roc-world module)"
