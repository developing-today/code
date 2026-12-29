#!/usr/bin/env bash
# Usage: bash build.sh (no arguments), in the ID starter toolchain.
set -euo pipefail
if (($#)); then
  echo "Unexpected argument: $1" >&2
  exit 2
fi
cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")"
export ROC="${ROC:-roc}"
source ../roc-toolchain.sh
# ABI contract: ../roc-world/ABI.md (Plaza ABI v1: 16 plaza_* exports +
# linear memory, plaza_abi_version() -> 1, paired guest-profile getters,
# zero imports) via ../roc-web-wasm/platform.roc and host.wasm.
host=../roc-web-wasm
if [[ ! -f $host/targets/wasm32/host.wasm ]]; then bash "$host/build-host.sh"; fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=rules.wasm
"${WASM_OPT:-wasm-opt}" -Os --all-features rules.wasm -o rules.wasm.opt
"${WASM_TOOLS:-wasm-tools}" strip rules.wasm.opt -o rules.wasm
rm -f rules.wasm.opt
"${WASM_TOOLS:-wasm-tools}" validate rules.wasm
