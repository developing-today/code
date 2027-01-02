#!/usr/bin/env bash
# Usage: bash test/midway-browser.sh (no arguments), after installing
# the Explorer dependencies and playwright-core, in starter-tools.nix.
set -euo pipefail
if (($#)); then
  echo "Unexpected argument: $1" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export MIDWAY_STAGE
MIDWAY_STAGE=$(mktemp -d ./starter-stage.XXXXXXXX)
trap 'rm -rf -- "$MIDWAY_STAGE"' EXIT
dest="$MIDWAY_STAGE/try"
web=../id/examples/roc-web-wasm
mkdir -p "$dest/player/apps" "$dest/tables" "$dest/community"
cp -r community/. "$dest/community/"
cp tables/{index.html,app.mjs,workshop.css,table.mjs,table-enhance.mjs} "$dest/tables/"
cp starter/{index.html,app.mjs,model.mjs,tools.mjs,compare.mjs,style.css} "$dest/"
cp "$web/web/runtime.mjs" "$dest/"
cp player/{index.html,player.mjs,loomdeep.mjs,forms.mjs,commands.mjs,borough.mjs,tiles.mjs,player.css} "$dest/player/"
mkdir -p "$dest/player/club" "$dest/player/touch"
cp player/touch/*.mjs "$dest/player/touch/"
cp player/club/{gallery,view,tap,boards,board-engine,casino,cards,dice,arcade,console,playhouse,scores,app-services,score-proof,competition,atlas,parlor,retro,flight,expedition,checker,garden,grid-canvas,cli-sprites,classics,motion,profile,identity,pacifism,pair,peers,rhythm}.mjs "$dest/player/club/"
cp player/club/{garden,pair}.css "$dest/player/club/"
cp player/notebook-library.mjs "$dest/player/"
cp "$web/web/"{renderer.mjs,runtime.mjs,live-session.mjs,run-replay.mjs,midway.mjs,styles.css} "$dest/player/"
cp player/{saves,checkpoints,progress,graph-sync,graph-read,hold,default-controls,virtual-stick,boards,board-bot,checklist,checklist-localization,cloud,vault,notebook,activity,audio-bridge,run-trail,replay-viewer,replay-overlay,auto-hints,graph-client,graph-explorer,link-preview,transclude,non-roc-bridge,ui-layout-prefs}.mjs "$dest/player/"
cp player/{boards,checklist,vault,replay,graph-explorer}.css "$dest/player/"
mkdir -p "$dest/graph"
cp graph/blake3.mjs "$dest/graph/blake3.mjs"
mkdir -p "$dest/platforms" "$dest/src"
cp platforms/{system-registry,diagnostics-panel,notices-panel,first-load-notice}.mjs "$dest/platforms/"
cp src/ui-layout-prefs.mjs "$dest/src/"
node --input-type=module - "$dest" <<'JS'
import { midway } from "../id/examples/roc-web-wasm/web/midway.mjs";
import { readFileSync, writeFileSync } from "node:fs";
import { classics } from "./player/club/classics.mjs";
const games = JSON.parse(readFileSync("src/packaged.json","utf8")).filter(x=>midway.has(x.id)||classics.has(x.id)||x.id==="copper-current");
writeFileSync(process.argv[2]+"/player/catalog.json", JSON.stringify(games));
JS
mapfile -t ids < <(node -e 'for (const row of require(process.argv[1])) console.log(row.id)' "$dest/player/catalog.json")
mapfile -t everyday < <(node --input-type=module -e 'import { everyday } from "./src/everyday.mjs"; for (const id of everyday) console.log(id)')
bash "$web/build-apps.sh" "${ids[@]}" "${everyday[@]}"
for id in "${ids[@]}"; do
  cp "$web/web/apps/$id-web.wasm" "$dest/player/apps/"
done
for id in "${everyday[@]}"; do
  cp "$web/web/apps/$id-web.wasm" "$dest/$id.wasm"
done
node portable.mjs "$dest"
CHROME_BIN="$(command -v chromium)" node --experimental-transform-types test/player-browser.mjs --midway
if [[ -n ${GITHUB_ACTIONS:-} ]]; then
  mkdir -p ../../target/fleet-output
  cp "$dest/midway.download" ../../target/fleet-output/ID-Midway.html
fi
