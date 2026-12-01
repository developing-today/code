#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh

if [ ! -f ../../../examples/roc-stdio/targets/x64musl/libhost.a ]; then
  (cd ../../../examples/roc-stdio && bash ./build-host.sh >/dev/null)
fi

"$ROC" build main.roc --target=x64musl --output=recommendations-stdio
echo "Built recommendations-stdio (native x64musl roc-stdio binary)"
