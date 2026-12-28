#!/usr/bin/env bash
# Usage: build.sh takes no arguments.
set -euo pipefail
if (( $# )); then
  printf 'Unexpected argument: %s\n' "$1" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
exec bash ../../../examples/roc-web-wasm/build-compact.sh brass-lantern-if
