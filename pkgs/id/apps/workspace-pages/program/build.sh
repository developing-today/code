#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=workspace-pages.wasm
wasm-opt -Os --all-features workspace-pages.wasm -o workspace-pages.wasm.opt
mv workspace-pages.wasm.opt workspace-pages.wasm
wasm-tools strip workspace-pages.wasm -o workspace-pages.wasm.s
mv workspace-pages.wasm.s workspace-pages.wasm
wasm-tools validate workspace-pages.wasm
echo "Built workspace-pages.wasm (import-free Roc world module)"
