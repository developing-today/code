#!/usr/bin/env bash
# Usage: bash haven/stage.sh ./starter-stage.<token>/try from pkgs/id-explorer.
set -euo pipefail
if [[ $# != 1 || ! $1 =~ ^\./starter-stage\.[a-zA-Z0-9]+/try$ ]]; then
  echo 'Usage: bash haven/stage.sh ./starter-stage.<token>/try' >&2
  exit 2
fi
dest="$1"
mkdir -p "$dest"/{haven,signal,crew,community}
cp store/pairing-recovery.mjs store/device-id.mjs "$dest/haven/"
cp community/refresh.mjs community/target.mjs "$dest/community/"
cp haven/{index.html,style.css,scene.mjs,address.mjs,dock.mjs,app.mjs} "$dest/haven/"
cp signal/{index.html,style.css,model.mjs,app.mjs,preview.mjs} "$dest/signal/"
cp crew/{index.html,style.css,model.mjs,app.mjs} "$dest/crew/"
sed 's|fetch("./auth"|fetch("/try/store/auth"|; s/Sign in to publish/Sign in to visit the dock/' store/account.mjs >"$dest/haven/account.mjs"
node --input-type=module - "$dest/haven" <<'JS'
import {writeFileSync} from "node:fs";
import {sceneSvg} from "./haven/scene.mjs";
for (const port of [0,1,2]) {
  const svg=sceneSvg({port,pet:port,tier:port+1,decor:port+1,visitors:4,travel:port===1});
  writeFileSync(process.argv[2]+"/port-"+port+".svg",svg.replace('width="100%"','width="1000" height="480"'));
}
JS
