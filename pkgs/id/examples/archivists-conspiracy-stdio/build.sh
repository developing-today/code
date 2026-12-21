#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../roc-toolchain.sh
if [ ! -f ../roc-stdio/targets/x64musl/libhost.a ]; then
  (cd ../roc-stdio && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output=archivists-conspiracy
