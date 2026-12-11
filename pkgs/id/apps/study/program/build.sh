#!/usr/bin/env bash
# Usage: bash build.sh (no arguments)
set -euo pipefail
if (($# != 0)); then
  printf 'usage: bash build.sh\n' >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
if [ ! -f ../../../examples/roc-world/targets/x64musl/libhost.a ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output=study-world
echo "Built study-world (native x64musl roc-world binary)"
