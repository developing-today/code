#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../roc-toolchain.sh
# ABI contract: binds ../roc-stdio/platform.roc (native x64musl stdio host
# adapter in ../roc-stdio/targets/x64musl/libhost.a); see ../roc-world/ABI.md
# for the companion Plaza ABI v1 wasm32 contract.
if [ ! -f ../roc-stdio/targets/x64musl/libhost.a ]; then
  (cd ../roc-stdio && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output=clockwork-courier
