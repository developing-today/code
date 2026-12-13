#!/usr/bin/env bash
# Usage: bash test/haven-browser.sh, from the Explorer Fleet browser shell
# with the normal npm dependencies and playwright-core installed.
set -euo pipefail
if (($#)); then echo 'Usage: bash test/haven-browser.sh' >&2; exit 2; fi
cd "$(dirname "${BASH_SOURCE[0]}")/.."
stage="$(mktemp -d ./starter-stage.XXXXXXXX)"
trap 'rm -rf -- "$stage"' EXIT
dest="$stage/try"
bash haven/stage.sh "$dest"
web=../id/examples/roc-web-wasm
bash "$web/build-apps.sh" sky-courier
mkdir -p "$dest/player/apps" "$dest/community"
cp community/refresh.mjs "$dest/community/"
cp "$web/web/apps/sky-courier-web.wasm" "$dest/player/apps/"
cp "$web/web/runtime.mjs" "$dest/"
node haven/portable.mjs "$dest"
export HAVEN_STAGE="$stage"
export CHROME_BIN="$(command -v chromium)"
node test/haven-browser.mjs
