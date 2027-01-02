#!/usr/bin/env bash
# Usage: bash build-starter.sh (no arguments). Run in starter-tools.nix.
set -euo pipefail
if (($#)); then
  echo "usage: bash build-starter.sh" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
stage="$(mktemp -d ./starter-stage.XXXXXXXX)"
cleanup() {
  local status=$?
  local pids
  pids="$(jobs -p 2>/dev/null || true)"
  if [[ -n "$pids" ]]; then
    kill $pids 2>/dev/null || true
    wait $pids 2>/dev/null || true
  fi
  if command -v pkill >/dev/null 2>&1; then
    pkill -TERM -P "$$" 2>/dev/null || true
  fi
  rm -rf -- "$stage"
  return "$status"
}
trap cleanup EXIT
dest="$stage/try"
mkdir -p "$dest/flight"
cp starter/{index.html,app.mjs,model.mjs,tools.mjs,compare.mjs,style.css} "$dest/"
mkdir -p "$dest/tables"
cp tables/{index.html,workshop.css,app.mjs,table.mjs,table-enhance.mjs} "$dest/tables/"
cp ../id/examples/roc-web-wasm/web/runtime.mjs "$dest/"
bash haven/stage.sh "$dest"
bash live/stage.sh "$dest"
bash ../id/apps/sprite-studio/studio/stage.sh "$dest"
node stage-flight.mjs "$dest"
cp -r community/. "$dest/community/"
mkdir -p "$dest/pages"
cp pages/{index.html,editor.css,pages.css} "$dest/pages/"
node_modules/.bin/esbuild pages/app.mjs --bundle --format=esm \
  --external:../community/people.mjs --external:../player/club/identity.mjs --outfile="$dest/pages/app.mjs"
mkdir -p "$dest/graph"
cp graph/{index.html,graph.css} "$dest/graph/"
node_modules/.bin/esbuild graph/pack.mjs --bundle --format=esm --outfile="$dest/graph/pack.mjs"
node_modules/.bin/esbuild graph/browser-ordered.mjs --bundle --format=esm --outfile="$dest/graph/browser-ordered.mjs"
node_modules/.bin/esbuild graph/app.mjs --bundle --format=esm --outfile="$dest/graph/app.mjs"
mkdir -p "$dest/super/avatars"
cp super/avatars/actions.mjs "$dest/super/avatars/"
cp super/expressions.mjs "$dest/super/"
cp super/contacts.mjs "$dest/super/"
cp super/places.mjs "$dest/super/"
cp super/admin.mjs "$dest/super/"
cp super/room-text.mjs "$dest/super/"
node_modules/.bin/esbuild super/marks.mjs --bundle --minify --format=esm --outfile="$dest/super/marks.mjs"
cp super/{index.html,hotel.css,fixtures.css,sw.mjs,main.mjs,camera.mjs,controls.mjs,touch.mjs,walk.mjs,cabinet.mjs,arcade-games.mjs,cabinet-registry.mjs,cards.mjs,art.mjs,boards.mjs,wardrobe.mjs,atmosphere.mjs,backroom.mjs,curation.mjs,events.mjs,floor.mjs,graph-sync.mjs,history.mjs,labels.mjs,music-jukebox.mjs,play.mjs,postcards.mjs,rally.mjs,lanterns.mjs,scores.mjs,sdk.mjs,segments.mjs,safety.mjs,chat-log.mjs,forums.mjs,command-host.mjs,commands.mjs,command-config.mjs,sync.mjs,theme-dag.mjs,tube.mjs,warehouse-placement.mjs} "$dest/super/"
mkdir -p "$dest/warehouse-sim"
cp warehouse-sim/{index.html,style.css,app.mjs} "$dest/warehouse-sim/"
mkdir -p "$dest/store"
cp store/{index.html,store.mjs,search.mjs,collections.mjs,showcase.mjs,account.mjs,pairing-recovery.mjs,device-id.mjs,google.mjs,google-android.png,store.css,publish.mjs,publish.css,sw.js,manifest.webmanifest,icon.svg,wasm-preview.mjs} "$dest/store/"
if [[ -d store/cabinet-icons ]]; then
  cp -r store/cabinet-icons "$dest/store/cabinet-icons"
fi
if [[ -d store/screenshots ]]; then
  cp -r store/screenshots "$dest/store/screenshots"
fi
if [[ -d store/demos ]]; then
  cp -r store/demos "$dest/store/demos"
fi
cp "$dest/runtime.mjs" "$dest/store/"
# Regenerate on every release so new app manifests cannot silently disappear.
python3 catalog.py --write
web=../id/examples/roc-web-wasm
if [[ ${ID_BROWSER_SHARDS:-0} == 1 ]]; then
  python3 browser_shards.py collect
  bash "$web/build-host.sh"
else
  bash "$web/build-apps.sh"
fi
bash ../id/apps/loomdeep/realm/build.sh
bash ../id/examples/bloom-commons/build.sh
mkdir -p "$dest/garden"
cp ../id/examples/bloom-commons/rules.wasm "$dest/garden/"
bash ../id/apps/loomdeep/trail/build.sh
mkdir -p "$dest/realms"
bash ../id/apps/loomdeep/hollow/build.sh
cp ../id/apps/loomdeep/hollow/hollow.wasm "$dest/realms/"
cp realms/{hollow.html,hollow.svg,hollow.css,hollow.mjs,hollow-saves.mjs,town-art.mjs,town-panel.mjs,town-panel.css,mine-engine.mjs,mine-art.mjs} "$dest/realms/"
node realms/pack-hollow.mjs "$dest"
cp realms/{vale-game.mjs,vale-walk.mjs,vale-land.mjs,vale-art.mjs,vale-rules.mjs,vale-peers.mjs,vale.css,vale-look.mjs,vale-look.css,vale-bonds.mjs,vale-plots.mjs,vale-social.mjs,vale-circuit.mjs} "$dest/realms/"
cp realms/{expedition.html,trail.css,trail.mjs,cavern.mjs} ../id/apps/loomdeep/trail/trail.wasm "$dest/realms/"
cp realms/{index.html,style.css,app.mjs,map-art.mjs,party.mjs,party-engine.mjs,party.css,journeys.mjs,journeys.css} ../id/apps/loomdeep/realm/realm.wasm "$dest/realms/"
cp store/pairing-recovery.mjs store/device-id.mjs "$dest/realms/"
sed 's|fetch("./auth"|fetch("/try/store/auth"|; s/Sign in to publish/Sign in to play/' store/account.mjs >"$dest/realms/account.mjs"
wall=../id/examples/tutorials/notes-wall/web
bash "$wall/build.sh"
cp "$wall/notes-wall-web.wasm" "$web/web/apps/"
mkdir -p "$dest/player/apps" "$dest/player/replays" "$dest/src"
# Isolated execution is staged for admission checks only. No upload becomes runnable here.
mkdir -p "$dest/player/isolation"
cp player/isolation/instrument.mjs "$dest/player/isolation/"
node_modules/.bin/esbuild player/isolation/sandbox.mjs --bundle --format=esm --outfile="$dest/player/isolation/sandbox.mjs"
node_modules/.bin/esbuild player/isolation/worker.mjs --bundle --format=esm --outfile="$dest/player/isolation/worker.mjs"
cp player/replays/{index.html,library.css,evidence.mjs,library.mjs,params.mjs} "$dest/player/replays/"
cp src/replay-library.mjs "$dest/player/"
cp src/board-specs.mjs "$dest/src/"
cp src/vendored-cartridges.json "$dest/src/"
cp src/ui-layout-prefs.mjs "$dest/src/"
mkdir -p "$dest/leaderboards"
cp leaderboards/{index.html,leaderboards.css,leaderboards.mjs} "$dest/leaderboards/"
node_modules/.bin/esbuild graph/remote.mjs --bundle --format=esm --outfile="$dest/player/replay-graph.mjs"
cp player/{index.html,player.mjs,loomdeep.mjs,forms.mjs,commands.mjs,borough.mjs,tiles.mjs,player.css} "$dest/player/"
mkdir -p "$dest/player/club" "$dest/player/touch"
cp player/touch/*.mjs "$dest/player/touch/"
cp player/club/{gallery,view,tap,boards,board-engine,casino,cards,dice,arcade,console,playhouse,scores,app-services,score-proof,competition,atlas,parlor,retro,flight,expedition,checker,garden,grid-canvas,cli-sprites,classics,motion,profile,identity,pacifism,pair,peers,rhythm}.mjs "$dest/player/club/"
cp player/club/{garden,pair}.css "$dest/player/club/"
cp player/notebook-library.mjs "$dest/player/"
cp "$web/web/"{renderer.mjs,runtime.mjs,live-session.mjs,run-replay.mjs,midway.mjs,styles.css} "$dest/player/"
cp player/{saves,checkpoints,progress,graph-sync,graph-read,hold,default-controls,virtual-stick,boards,board-bot,checklist,checklist-localization,cloud,vault,notebook,activity,audio-bridge,run-trail,replay-viewer,replay-overlay,private-history,auto-hints,graph-client,graph-explorer,link-preview,transclude,non-roc-bridge,ui-layout-prefs}.mjs "$dest/player/"
cp player/{boards,checklist,vault,replay,graph-explorer}.css "$dest/player/"
cp graph/blake3.mjs "$dest/graph/blake3.mjs"
mkdir -p "$dest/player/locales/checklist"
cp ../id/apps/checklist/locales/{catalogue.json,en-US.ftl,ar.example.ftl} "$dest/player/locales/checklist/"
printf '%s\n' 'export { inspect } from "./src/run-evidence.mjs"' | node_modules/.bin/esbuild --bundle --format=esm --outfile="$dest/player/replay-inspect.mjs"
if [[ -f player/replay-worker.mjs ]]; then
  cp player/replay-worker.mjs "$dest/player/"
  node_modules/.bin/esbuild "$dest/player/replay-worker.mjs" --bundle --format=esm --outfile="$stage/validator.mjs"
  mv "$stage/validator.mjs" "$dest/player/replay-worker.mjs"
fi
node --input-type=module - "$dest/player" <<'JS'
import { createHash } from "node:crypto";
import { readFileSync, copyFileSync, writeFileSync } from "node:fs";
import { everyday } from "./src/everyday.mjs";
const target = process.argv[2];
const entries = JSON.parse(readFileSync("src/packaged.json","utf8")).filter(x=>!x.service);
for (const entry of entries) {
  const wasm = entry.id+"-web.wasm";
  const src = "../id/examples/roc-web-wasm/web/apps/"+wasm;
  copyFileSync(src, target+"/apps/"+wasm);
  entry.wasmSha256 = createHash("sha256").update(readFileSync(src)).digest("hex");
}
writeFileSync(target+"/catalog.json", JSON.stringify(entries));
for (const id of everyday) copyFileSync(target+"/apps/"+id+"-web.wasm",target+"/../"+id+".wasm");
JS
cp "$dest/player/apps/launchpad-web.wasm" "$dest/store/launchpad.wasm"
cp -r services "$dest/services"
bash platforms/stage.sh "$dest"
mkdir -p "$dest/system" "$dest/platforms/adapters" "$dest/platforms/notices" "$dest/platforms/fixtures" "$dest/platforms/ram-watch"
cp system/{index.html,system.mjs,system.css,debugger-panel.mjs,controller-pad.mjs,vm-audio.mjs} "$dest/system/"
cp platforms/{system-registry,adapter-contract,cartridge-manifest,save-envelope,sha256,wasm-interpreter,console-switcher,chip8-console,diagnostics-panel,notices-panel,first-load-notice,vm-watch,vm-replay,vm-telemetry}.mjs "$dest/platforms/"
cp platforms/ram-watch/*.mjs "$dest/platforms/ram-watch/"
cp platforms/adapters/*.mjs "$dest/platforms/adapters/"
cp platforms/notices/*.json platforms/notices/THIRD_PARTY_NOTICES.md "$dest/platforms/notices/"
cp -r platforms/fixtures/. "$dest/platforms/fixtures/"
cp platforms/cart-{liko12,pico8,tic80,zlib}.mjs "$dest/platforms/"
mkdir -p "$dest/peers"
cp ../id/peer-explorer/public/{index.html,view.css} "$dest/peers/"
node_modules/.bin/esbuild ../id/peer-explorer/main.ts --bundle --format=esm --outfile="$dest/peers/main.js"
mkdir -p "$dest/reach"
cp live/lanes.mjs "$dest/live/"
cp reach/{app,sprint,world,mesh,iroh,protocol,sea,rescue,rescue-sprites,rescue-waters,rescue-audio,rescue-chart,surf,surf-records,surf-replay,surf-viewer,wake-proof,surf-music,surf-scene,surf-world}.mjs reach/{index.html,reach.css} "$dest/reach/"
node stage-iroh.mjs "$dest"
node portable.mjs "$dest"
node haven/portable.mjs "$dest"
# Archive the exact hybrid JS simulation alongside the Aurora Reach guest.
cp reach/wake-worker.mjs "$dest/reach/"
node_modules/.bin/esbuild "$dest/reach/wake-worker.mjs" --bundle --format=esm --outfile="$stage/wake-validator.mjs"
mv "$stage/wake-validator.mjs" "$dest/reach/wake-worker.mjs"
node test/catalog-runtime.mjs "$dest"
# Validate every staged digest and its metered form before publishing.
# Compiler vectorization can change even when the app source is identical.
ID_OWNED_PLAYER="$dest/player" node test/browser-metering.mjs
# Play each app: none may crash, lose its save, or be too heavy to compile.
node test/play-catalog.mjs "$dest"
# Publish only the allowlisted files, and only after all builds succeed.
rm -rf -- built/try
mkdir -p built
mv "$dest" built/try
