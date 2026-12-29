#!/usr/bin/env bash
# Usage: bash stage.sh DEST. Run from pkgs/id-explorer with the starter toolchain.
set -euo pipefail
if (($# != 1)) || [[ -z ${1:-} || $1 == -* ]]; then
  printf 'Usage: bash stage.sh DEST (received %s)\n' "$*" >&2
  exit 2
fi
src=../id/apps/sprite-studio/studio
catalog=../id/packages/id-sprites/tools/kenney
dest="$1/sprites"
mkdir -p "$dest/assets/tiny-town"
bash graph/kenney/stage.sh "$1"
cp graph/picker.css "$dest/"
node_modules/.bin/esbuild graph/sdk.mjs --bundle --format=esm --outfile="$dest/sdk.mjs"
node_modules/.bin/esbuild "$src/url-reader.mjs" --bundle --format=esm --outfile="$dest/url-reader.mjs"
cp "$src/index.html" "$src/studio.css" "$dest/"
cp "$catalog/catalog.json" "$dest/assets/"
cp "$catalog/tiny-town/"{town.png,License.txt} "$dest/assets/tiny-town/"
node_modules/.bin/esbuild "$src/studio.mjs" --bundle --format=esm --outfile="$dest/studio.mjs"
node_modules/.bin/esbuild graph/pilot.mjs --bundle --format=esm --outfile="$dest/pilot.mjs"
# A plain copy resolves account's sibling imports inside sprites/, where
# the device and pairing modules do not exist. Keep absolute store URLs.
node_modules/.bin/esbuild store/account.mjs --bundle --format=esm --external:'/try/*' --outfile="$dest/account.mjs"
