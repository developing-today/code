#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=irc.wasm
wasm-opt -Os --all-features irc.wasm -o irc.wasm.opt
mv irc.wasm.opt irc.wasm
wasm-tools strip irc.wasm -o irc.wasm.s
mv irc.wasm.s irc.wasm
wasm-tools validate irc.wasm
echo "Built irc.wasm (import-free Roc world module)"
