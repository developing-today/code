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

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=paste-vault.wasm
"$WASM_OPT" -Os --all-features paste-vault.wasm -o paste-vault.wasm.opt
mv paste-vault.wasm.opt paste-vault.wasm
"$WASM_TOOLS" strip paste-vault.wasm -o paste-vault.wasm.s
mv paste-vault.wasm.s paste-vault.wasm
"$WASM_TOOLS" validate paste-vault.wasm
echo "Built paste-vault.wasm (import-free roc-world module)"
