#!/usr/bin/env bash
# Builds the native x64musl auction-inspector binary against the 3-callback
# stdio ABI (`roc_init`, `roc_update`, `roc_view`) in `../roc-stdio/platform.roc`.
# Distinct from the 16-export wasm32 `plaza_*` ABI (`../roc-world/ABI.md`) and
# the 14-export wasm32 `web_*` ABI (`../roc-web-wasm/ABI.md`).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../roc-toolchain.sh
if [ ! -f ../roc-stdio/targets/x64musl/libhost.a ]; then
  (cd ../roc-stdio && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output=auction-inspector
