#!/usr/bin/env bash
# Usage: bash build.sh (no arguments)
set -euo pipefail
if (( $# )); then
    echo 'usage: bash build.sh' >&2
    exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
source ../roc-toolchain.sh
bash ../roc-stdio/build-host.sh
"$ID_ROC_BIN" build main.roc --target=x64musl --output=flock-stdio
