#!/usr/bin/env bash
# Usage: bash build.sh (no arguments)
set -euo pipefail
if (($# != 0)); then
  printf 'usage: bash build.sh\n' >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
if [ ! -f ../../../examples/roc-stdio/targets/x64musl/libhost.a ]; then
  (cd ../../../examples/roc-stdio && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output=lending-stdio
echo "Built lending-stdio (native x64musl roc-stdio binary)"
