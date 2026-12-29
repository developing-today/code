#!/usr/bin/env bash
# Usage: bash build.sh (no arguments), in the ID starter toolchain.
set -euo pipefail
if (($#)); then
  echo "Unexpected argument: $1" >&2
  exit 2
fi
cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
host=../../../examples/roc-web-wasm
if [[ ! -f $host/targets/wasm32/host.wasm ]]; then bash "$host/build-host.sh"; fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=hollow.wasm
"${WASM_OPT:-wasm-opt}" -Os --all-features hollow.wasm -o hollow.wasm.opt
"${WASM_TOOLS:-wasm-tools}" strip hollow.wasm.opt -o hollow.wasm
rm -f hollow.wasm.opt
"${WASM_TOOLS:-wasm-tools}" validate hollow.wasm
