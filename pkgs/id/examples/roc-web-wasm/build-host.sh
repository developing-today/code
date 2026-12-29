#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
ZIG="${ZIG:-zig}"
# Builds the freestanding wasm32 browser host adapter into targets/wasm32/host.wasm.
# ABI reference: compiles `./host/build.zig` into `targets/wasm32/host.wasm`
# for `./platform.roc` (14 `web_*` exports + linear `memory`,
# `web_abi_version() -> 1`, mirroring `../roc-world/ABI.md`).
(cd host && "$ZIG" build)
echo "Built targets/wasm32/host.wasm"
