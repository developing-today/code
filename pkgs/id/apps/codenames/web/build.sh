#!/usr/bin/env bash
# CLI contract: accepts no positional arguments or options.
set -euo pipefail

usage() {
  echo "Usage: bash build.sh" >&2
}

if [[ $# -ne 0 ]]; then
  usage
  echo "Error: unaccounted argument(s): $*" >&2
  exit 2
fi

cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=codenames-web.wasm
"$WASM_OPT" -Os --all-features codenames-web.wasm -o codenames-web.wasm.opt
mv codenames-web.wasm.opt codenames-web.wasm
"$WASM_TOOLS" strip codenames-web.wasm -o codenames-web.wasm.stripped
mv codenames-web.wasm.stripped codenames-web.wasm
"$WASM_TOOLS" validate codenames-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget codenames codenames-web.wasm
