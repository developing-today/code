#!/usr/bin/env bash
# Usage: bash build-starter.sh (no arguments). Run in starter-tools.nix.
set -euo pipefail
if (($#)); then
  echo "usage: bash build-starter.sh" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
stage="$(mktemp -d ./starter-stage.XXXXXXXX)"
trap 'rm -rf -- "$stage"' EXIT
dest="$stage/try"
mkdir -p "$dest/flight"
cp starter/{index.html,app.mjs,model.mjs,style.css} "$dest/"
cp ../id/examples/roc-web-wasm/web/runtime.mjs "$dest/"
cp ../id/examples/flock-view/{index.html,flight.css,flight.js} "$dest/flight/"
mkdir -p "$dest/graph"
cp graph/{index.html,graph.css} "$dest/graph/"
node_modules/.bin/esbuild graph/app.mjs --bundle --format=esm --outfile="$dest/graph/app.mjs"
mkdir -p "$dest/store"
cp store/{index.html,store.mjs,store.css,publish.mjs,publish.css} "$dest/store/"
cp "$dest/runtime.mjs" "$dest/store/"
for app in bill-split recipe-scaler launchpad; do
  bash "../id/apps/$app/web/build.sh"
  cp "../id/apps/$app/web/$app-web.wasm" "$dest/$app.wasm"
done
mv "$dest/launchpad.wasm" "$dest/store/"
mkdir -p "$dest/peers"
cp ../id/peer-explorer/public/{index.html,view.css} "$dest/peers/"
node_modules/.bin/esbuild ../id/peer-explorer/main.ts --bundle --format=esm --outfile="$dest/peers/main.js"
node portable.mjs "$dest"
# Publish only the allowlisted files, and only after both builds succeed.
rm -rf -- built/try
mkdir -p built
mv "$dest" built/try
