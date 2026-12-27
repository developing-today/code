#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
ZIG="${ZIG:-zig}"
# Builds the freestanding wasm host adapter into targets/wasm32/host.wasm.
# ABI reference: compiles `./host/build.zig` into `targets/wasm32/host.wasm`
# implementing `./ABI.md` (Plaza ABI v1: 16 `plaza_*` exports + linear memory,
# `plaza_abi_version() -> 1`) for `./platform.roc` and `./platform-pure.roc`.
(cd host && "$ZIG" build)
echo "Built targets/wasm32/host.wasm"
