#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=sticky-didit.wasm
wasm-opt -Os --all-features sticky-didit.wasm -o sticky-didit.wasm.opt
mv sticky-didit.wasm.opt sticky-didit.wasm
wasm-tools strip sticky-didit.wasm -o sticky-didit.wasm.s
mv sticky-didit.wasm.s sticky-didit.wasm
wasm-tools validate sticky-didit.wasm
echo "Built sticky-didit.wasm (import-free Roc world module)"
