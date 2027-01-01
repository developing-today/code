#!/usr/bin/env bash
# Usage: build.sh (no arguments). ROC_STDIO_TARGET selects x64musl or arm64musl.
set -euo pipefail
if (($#)); then
  echo "usage: build.sh (takes no arguments)" >&2
  exit 2
fi
export ROC_STDIO_TARGET="${ROC_STDIO_TARGET-x64musl}"
case "$ROC_STDIO_TARGET" in
x64musl | arm64musl) ;;
*)
  echo "build.sh: ROC_STDIO_TARGET must be x64musl or arm64musl" >&2
  exit 2
  ;;
esac
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
if [ ! -s "../../../examples/roc-stdio/targets/$ROC_STDIO_TARGET/libhost.a" ]; then
  bash ../../../examples/roc-stdio/build-host.sh
fi
"$ROC" build --no-cache main.roc --target="$ROC_STDIO_TARGET" --output=chip8-stdio
echo "Built chip8-stdio ($ROC_STDIO_TARGET)"
