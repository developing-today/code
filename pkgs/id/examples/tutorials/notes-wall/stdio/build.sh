#!/usr/bin/env bash
# Builds the native x64musl stdio binary against ../../../roc-stdio/platform.roc
# (`roc_init`, `roc_update`, `roc_view` over stdin/stdout). Distinct from the
# Plaza ABI v1 Wasm build in ../program/ (../../../roc-world/ABI.md) and the
# roc-web-wasm ABI v1 build in ../web/ (../../../roc-web-wasm/ABI.md).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../roc-toolchain.sh

if [ ! -f ../../../roc-stdio/targets/x64musl/libhost.a ]; then
  (cd ../../../roc-stdio && bash ./build-host.sh >/dev/null)
fi

"$ROC" build main.roc --target=x64musl --output=notes-wall-stdio
echo "Built notes-wall-stdio (native x64musl roc-stdio binary)"
