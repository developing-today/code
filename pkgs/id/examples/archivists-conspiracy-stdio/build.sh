#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../roc-toolchain.sh
# ABI reference: builds `./main.roc` against `../roc-stdio/platform.roc`
# (native `x64musl` 3-callback stdio ABI via `../roc-stdio/build-host.sh`),
# distinct from the Wasm Plaza ABI in `../roc-world/ABI.md`.
if [ ! -f ../roc-stdio/targets/x64musl/libhost.a ]; then
  (cd ../roc-stdio && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output=archivists-conspiracy
