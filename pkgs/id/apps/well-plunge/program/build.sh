#!/usr/bin/env bash
# Operator script argument contract (#3352): strict parser, rejects any unexpected argument with exit 2.
# Usage: build.sh (no arguments).
set -euo pipefail
if (($#)); then
  echo "Unexpected argument: $1" >&2
  exit 2
fi
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec bash "$here/../../../scripts/build-midway.sh" "$here"
