#!/usr/bin/env bash
# Copy only the browser assets to a new directory. The caller owns the HTTP server.
# Stages ../roc-web-wasm/web/runtime.mjs with the wasm32 build of ../flock-roc/web/main.roc
# (../roc-web-wasm/platform.roc); see ../roc-web-wasm/ABI.md for web_* ABI v1.
set -euo pipefail
if [[ $# != 1 || -z "$1" ]]; then
  echo "usage: bash stage.sh NEW_DIRECTORY" >&2
  exit 2
fi
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
test -s "$here/../flock-roc/web/flock.wasm" || {
  echo "Build the steering module with bash ../flock-roc/verify.sh first" >&2
  exit 1
}
mkdir -- "$1"
mkdir -p -- "$1"/{flock-view,roc-web-wasm/web,flock-roc/web}
cp -- "$here"/{live.html,live.css,live.mjs,flock.mjs,index.html,flight.css,flight.js} "$1/flock-view/"
cp -- "$here/../roc-web-wasm/web/runtime.mjs" "$1/roc-web-wasm/web/"
cp -- "$here/../flock-roc/web/flock.wasm" "$1/flock-roc/web/"
