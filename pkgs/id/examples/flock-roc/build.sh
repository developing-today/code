#!/usr/bin/env bash
# Usage: bash build.sh (no arguments)
# Builds the native x64musl stdio binary against ../roc-stdio/platform.roc
# (`roc_init`, `roc_update`, `roc_view` over stdin/stdout). Distinct from
# Plaza ABI v1 Wasm modules (../roc-world/ABI.md) and the companion
# roc-web-wasm ABI v1 guest in web/main.roc (../roc-web-wasm/ABI.md).
set -euo pipefail
if (( $# )); then
    echo 'usage: bash build.sh' >&2
    exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
source ../roc-toolchain.sh
bash ../roc-stdio/build-host.sh
"$ID_ROC_BIN" build main.roc --target=x64musl --output=flock-stdio
