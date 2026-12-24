#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../roc-toolchain.sh
# ABI reference: builds `./main.roc` against `../roc-stdio/platform.roc`
# (refreshing `libhost.a` via `../roc-stdio/build-host.sh`) for the 3-callback
# native `x64musl` stdio ABI (`init`, `update`, `view`), distinct from the
# 16-export `plaza_*` Wasm ABI in `../roc-world/ABI.md`.
if [ ! -f ../roc-stdio/targets/x64musl/libhost.a ]; then
  (cd ../roc-stdio && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output=tetromino-stdio
