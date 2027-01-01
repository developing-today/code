#!/usr/bin/env bash
set -euo pipefail
if (($#)); then
  printf 'usage: build-host.sh (takes no arguments; unexpected: %q)\n' "$1" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
# Nix stages one immutable host in all six platform directories before
# building the examples. Recompiling here can encode a different source
# root in the relocatable object and overwrite the staged siblings.
if [[ ${ID_ROC_STAGED_HOST+x} ]]; then
  if [[ ! -f $ID_ROC_STAGED_HOST || ! -s $ID_ROC_STAGED_HOST || ! -f targets/wasm32/host.wasm ]] || ! cmp -s -- "$ID_ROC_STAGED_HOST" targets/wasm32/host.wasm; then
    echo 'build-host.sh: staged world host mismatch' >&2
    exit 1
  fi
  exit 0
fi
ZIG="${ZIG:-zig}"
if [[ $ZIG == */* ]]; then
  [[ -x $ZIG ]] || {
    printf 'build-host.sh: ZIG is not executable: %q\n' "$ZIG" >&2
    exit 1
  }
else
  command -v "$ZIG" >/dev/null 2>&1 || {
    printf 'build-host.sh: ZIG not found on PATH: %q\n' "$ZIG" >&2
    exit 1
  }
fi
[[ -f host/build.zig ]] || {
  echo 'build-host.sh: missing host/build.zig' >&2
  exit 1
}
# Builds the freestanding wasm host adapter into targets/wasm32/host.wasm.
# ABI reference: compiles `./host/build.zig` into `targets/wasm32/host.wasm`
# implementing `./ABI.md` (Plaza ABI v1: 16 `plaza_*` exports + linear memory,
# `plaza_abi_version() -> 1`) for `./platform.roc` and `./platform-pure.roc`.
(cd host && "$ZIG" build)
[[ -s targets/wasm32/host.wasm ]] || {
  echo 'build-host.sh: build completed without producing targets/wasm32/host.wasm' >&2
  exit 1
}
for sibling in html gopher gemini telnet ssh; do
  if [[ -f "../roc-${sibling}/platform.roc" ]]; then
    mkdir -p "../roc-${sibling}/targets/wasm32"
    cp targets/wasm32/host.wasm "../roc-${sibling}/targets/wasm32/host.wasm"
  fi
done
echo "Built targets/wasm32/host.wasm"
