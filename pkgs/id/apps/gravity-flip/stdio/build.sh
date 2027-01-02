#!/usr/bin/env bash
# Usage: build.sh (no arguments).
# Operator script argument contract (#3352): refuses any unexpected arguments with exit 2.
set -euo pipefail
if (($#)); then
  echo "Unexpected argument: $1" >&2
  exit 2
fi
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec bash "$here/../../../scripts/build-midway.sh" "$here"
