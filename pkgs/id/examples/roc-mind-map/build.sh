#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../roc-toolchain.sh

if [ -z "${WASM_TOOLS:-}" ]; then
  if command -v wasm-tools >/dev/null 2>&1; then
    WASM_TOOLS="wasm-tools"
  else
    STORE_TOOL=$(ls -d /nix/store/*-wasm-tools-*/bin/wasm-tools 2>/dev/null | head -n1 || true)
    if [ -n "$STORE_TOOL" ] && [ -x "$STORE_TOOL" ]; then
      WASM_TOOLS="$STORE_TOOL"
    else
      WASM_TOOLS="nix run nixpkgs#wasm-tools --"
    fi
  fi
fi

if [ -z "${WASM_OPT:-}" ]; then
  if command -v wasm-opt >/dev/null 2>&1; then
    WASM_OPT="wasm-opt"
  else
    STORE_OPT=$(ls -d /nix/store/*-binaryen-*/bin/wasm-opt 2>/dev/null | head -n1 || true)
    if [ -n "$STORE_OPT" ] && [ -x "$STORE_OPT" ]; then
      WASM_OPT="$STORE_OPT"
    else
      WASM_OPT="nix shell nixpkgs#binaryen --command wasm-opt"
    fi
  fi
fi

# ABI contract: ../roc-world/ABI.md (Plaza ABI v1: 16 plaza_* exports +
# linear memory, plaza_abi_version() -> 1, paired guest-profile getters,
# zero imports) and ../roc-world/platform.roc.
(cd ../roc-world && bash ./build-host.sh >/dev/null)
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=mind-map.wasm

# Same size discipline as roc-grid: optimize, strip DWARF, keep the name section
# so Wasmtime traps still resolve, then validate the import-free module.
$WASM_OPT -Os --all-features mind-map.wasm -o mind-map.wasm.opt
mv mind-map.wasm.opt mind-map.wasm
$WASM_TOOLS strip mind-map.wasm -o mind-map.wasm.stripped
mv mind-map.wasm.stripped mind-map.wasm
$WASM_TOOLS validate mind-map.wasm
echo "Built mind-map.wasm (import-free Roc world module)"
