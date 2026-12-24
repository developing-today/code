#!/usr/bin/env bash
# Builds `notes-wall.wasm` against `../../../roc-world/targets/wasm32/host.wasm`
# on the 16-export wasm32 Plaza `plaza_*` ABI (`../../../roc-world/ABI.md`,
# `plaza_abi_version() -> 1`; distinct from the 14-export `web_*` ABI in
# `../../../roc-web-wasm/ABI.md` and `../../../roc-stdio/platform.roc`).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../roc-toolchain.sh

WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"

if [ ! -f ../../../roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../roc-world && bash ./build-host.sh >/dev/null)
fi

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=notes-wall.wasm
"$WASM_OPT" -Os --all-features notes-wall.wasm -o notes-wall.wasm.opt
mv notes-wall.wasm.opt notes-wall.wasm
"$WASM_TOOLS" strip notes-wall.wasm -o notes-wall.wasm.s
mv notes-wall.wasm.s notes-wall.wasm
"$WASM_TOOLS" validate notes-wall.wasm
echo "Built notes-wall.wasm (roc-world module)"
