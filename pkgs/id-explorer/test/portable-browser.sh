#!/usr/bin/env bash
# Usage: bash test/portable-browser.sh (no arguments) in starter-tools.nix
# with browser=true and playwright-core installed in pkgs/id-explorer.
set -euo pipefail
if (($#)); then
  echo 'usage: bash test/portable-browser.sh' >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")/.."
node --test test/player-commands.test.mjs test/saves.test.mjs
ids=$(node --input-type=module -e 'import { portable } from "./player/saves.mjs"; console.log([...portable].join("\n"))')
mapfile -t apps <<<"$ids"
bash ../id/examples/roc-web-wasm/build-apps.sh "${apps[@]}"
CHROME_BIN="$(command -v chromium)" node --experimental-transform-types test/portable-browser.mjs
