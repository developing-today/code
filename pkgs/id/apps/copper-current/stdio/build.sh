#!/usr/bin/env bash
# CLI: accepts no positional arguments.
if (($# != 0)); then
  printf "usage: %s\n" "$0" >&2
  exit 2
fi
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
if [ ! -f ../../../examples/roc-stdio/targets/x64musl/libhost.a ]; then
  (cd ../../../examples/roc-stdio && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output=copper-current-stdio
echo "Built copper-current-stdio (native roc-stdio binary)"
