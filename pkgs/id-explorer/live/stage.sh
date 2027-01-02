#!/usr/bin/env bash
# Usage: bash live/stage.sh ./starter-stage.<id>/try
set -euo pipefail
if [[ $# != 1 || ! $1 =~ ^\./starter-stage\.[a-zA-Z0-9]+/try$ || ! -d $1 ]]; then
  echo 'Usage: bash live/stage.sh ./starter-stage.<id>/try' >&2
  exit 2
fi
dest=$1
app=../id/examples/roc-kit-live
runtime=../id/examples/roc-web-wasm
mkdir "$dest/live"
mkdir "$dest/live/races"
cp live/races/{index.html,race.css,race.mjs,course.mjs,powerboat.mjs,racecar.mjs,sailboat.mjs,ski.mjs,world.mjs} "$dest/live/races/"
cp "$app/web/"{index.html,river.mjs} "$dest/live/"
# Apply Launchpad's presentation only to the web host. Keep the Roc example,
# session logic, controls and downloadable edition independent of the hotel.
cat live/cabinet.mjs "$app/web/live.mjs" >"$dest/live/live.mjs"
cat "$app/web/live.css" live/cabinet.css >"$dest/live/live.css"
cp "$runtime/web/run-replay.mjs" "$dest/live/run-replay.mjs"
cp "$runtime/web/live-session.mjs" "$dest/live/session.mjs"
cp "$runtime/web/live-controls.mjs" "$dest/live/controls.mjs"
(
  cd ../id
  source examples/roc-toolchain.sh
  bash examples/roc-web-wasm/build-host.sh
  "$ID_ROC_BIN" test examples/roc-kit-live/core/main.roc
  "$ID_ROC_BIN" build examples/roc-kit-live/web/main.roc --target=wasm32 --wasm-memory=8454144 --output="../id-explorer/$dest/live/driftline.wasm"
)
# Use the very same artifact for the Durable Object, browser and offline game.
python3 - "$dest" <<'PY'
from pathlib import Path
import sys
sys.path.insert(0, "../id/scripts")
from roc_kit_build import live_page
dest = Path(sys.argv[1])
root = Path("../id")
html = live_page(root, root / "examples/roc-kit-live/web", dest / "live/driftline.wasm")
(dest / "driftline.download").write_text(html, encoding="utf-8")
PY
