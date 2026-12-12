#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh

"$ROC" build main.roc --target=x64musl --output=default-view-stdio
echo "Built default-view-stdio (native x64musl roc-stdio binary)"
