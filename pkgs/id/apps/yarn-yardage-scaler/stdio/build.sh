#!/usr/bin/env bash
# Usage: build.sh takes no arguments.
set -euo pipefail
if [[ $# -ne 0 ]]; then
  echo "Usage: build.sh" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
if [[ ! -f ../../../examples/roc-stdio/targets/x64musl/libhost.a ]]; then
  (cd ../../../examples/roc-stdio && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output=yarn-yardage-scaler-stdio
