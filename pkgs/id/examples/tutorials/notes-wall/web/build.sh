#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../roc-toolchain.sh
# ABI reference: builds `./main.roc` against `../../../roc-web-wasm/platform.roc`
# (`../../../roc-web-wasm/ABI.md`, 14 `web_*` exports + linear `memory`,
# `web_abi_version() -> 1`; peer to `../../../roc-world/ABI.md`).

WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"

if [ ! -f ../../../roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../roc-web-wasm && bash ./build-host.sh >/dev/null)
fi

"$ROC" build --no-cache main.roc --target=wasm32 --wasm-memory=8454144 --output=notes-wall-web.wasm
"$WASM_OPT" -Os --all-features notes-wall-web.wasm -o notes-wall-web.wasm.opt
mv notes-wall-web.wasm.opt notes-wall-web.wasm
"$WASM_TOOLS" strip notes-wall-web.wasm -o notes-wall-web.wasm.s
mv notes-wall-web.wasm.s notes-wall-web.wasm
"$WASM_TOOLS" validate notes-wall-web.wasm
echo "Built notes-wall-web.wasm (roc-web-wasm module)"
