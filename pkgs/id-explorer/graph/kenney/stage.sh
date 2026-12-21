#!/usr/bin/env bash
# Usage: bash graph/kenney/stage.sh DEST, where DEST holds the assembled /try/.
set -euo pipefail
if [[ $# != 1 || -z ${1:-} || $1 == -* ]]; then
  echo 'Usage: bash graph/kenney/stage.sh DEST' >&2
  exit 2
fi
node "$(dirname "$0")/stage.mjs" "$1"
