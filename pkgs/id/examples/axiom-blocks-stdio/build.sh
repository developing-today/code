#!/usr/bin/env bash
# Native x64musl build of `main.roc` against `../roc-stdio/platform.roc` via
# `../roc-stdio/build-host.sh`; does not target `../roc-world/ABI.md` Wasm32.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../roc-toolchain.sh
if [ ! -f ../roc-stdio/targets/x64musl/libhost.a ]; then
  (cd ../roc-stdio && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output=axiom-blocks
