#!/usr/bin/env bash
# Build the Codenames line-oriented stdio executable.
# CLI contract: accepts no positional arguments or options.
set -euo pipefail

usage() {
  echo "Usage: bash build.sh" >&2
}

if [[ $# -ne 0 ]]; then
  usage
  echo "Error: unaccounted argument(s): $*" >&2
  exit 2
fi

cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
if [ ! -f ../../../examples/roc-stdio/targets/x64musl/libhost.a ]; then
  (cd ../../../examples/roc-stdio && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=x64musl --output=codenames-stdio
