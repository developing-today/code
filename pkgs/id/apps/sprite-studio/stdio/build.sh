#!/usr/bin/env bash
# Usage: build.sh takes no arguments.
if [[ $# -ne 0 ]]; then
  echo "Usage: build.sh" >&2
  exit 2
fi
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
bash ../../../packages/id-sprites/ensure-gallery.sh
platform=../../../examples/roc-stdio
out=sprite-studio-stdio
if [[ ! -f "$platform/targets/x64musl/libhost.a" ]]; then
  (cd "$platform" && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output="$out"
