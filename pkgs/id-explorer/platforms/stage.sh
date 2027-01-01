#!/usr/bin/env bash
# Usage: from pkgs/id-explorer, bash platforms/stage.sh STAGED_TRY_DIRECTORY
# Only a new child of the starter's temporary asset tree is supported.
set -euo pipefail
if [[ $# != 1 || ! $1 =~ ^\./starter-stage\.[[:alnum:]]+/try$ ]]; then
  echo "usage: bash platforms/stage.sh ./starter-stage.XXXXXXXX/try" >&2
  exit 2
fi
dest="$1/platforms"
mkdir -- "$dest"
dest="$(realpath "$dest")"
examples="$(realpath ../id/examples)"
source "$examples/roc-toolchain.sh"
cp platforms/{index.html,platform.css,platform.mjs,profiles.mjs} "$dest/"
# The original preview URL remains a stable alias. Share the module and assets.
mkdir -p -- "$1/runtimes/v1"
cp platforms/index.html "$1/runtimes/v1/"
for lang in roc rust zig; do
  cp "$examples/$lang-counter/counter.wasm" "$dest/$lang-counter.wasm"
done
cp ../id/apps/study/examples/si-prefixes.json "$dest/"
# Use the protocol platform targets themselves. The browser supplies a local
# presenter instead of opening TCP connections or accessing workspace data.
bash "$examples/roc-world/build-host.sh"
for host in html gopher gemini telnet ssh; do
  (cd "$examples/roc-$host" && "$ID_ROC_BIN" build demo.roc --target=wasm32 --wasm-memory=8454144 --output="$dest/roc-$host.wasm")
done
"$ID_ROC_BIN" build platforms/pure.roc --target=wasm32 --wasm-memory=8454144 --output="$dest/roc-world-pure.wasm"
bash ../id/apps/qotd/stdio/build.sh
cp ../id/apps/qotd/stdio/qotd-stdio "$dest/qotd-stdio.download"
wasm-tools parse platforms/trail.wat -o "$dest/trail.wasm"
for guest in "$dest"/*.wasm; do wasm-tools validate "$guest"; done
# The shared browser host already exists after building packaged ID apps.
(cd "$examples/flock-roc" && "$ID_ROC_BIN" build web/main.roc --target=wasm32 --wasm-memory=8454144 --output=web/flock.wasm)
wasm-tools validate "$examples/flock-roc/web/flock.wasm"
bash "$examples/flock-view/stage.sh" "$dest/flight"
