#!/usr/bin/env bash
# Usage: build.sh takes no arguments.
if [[ $# -ne 0 ]]; then
  echo "Usage: build.sh" >&2
  exit 2
fi
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
id="$(cd ../../.. && pwd)"
output="$PWD/launchpad-web.wasm"
tree="$(mktemp -d)"
trap 'rm -rf -- "$tree"' EXIT
export LC_ALL=C BINARYEN_CORES=1
export ZIG_GLOBAL_CACHE_DIR="$tree/zig-cache"

# Keep a compact, path-independent ABI host and package tree private to
# this app. A browser shard may be building from the shared host in
# parallel; never replace that host or reuse another app's Roc cache.
web="$tree/examples/roc-web-wasm"
app="$tree/apps/launchpad"
mkdir -p "$web/host" "$tree/examples/roc-world" "$tree/packages" "$app/core" "$app/web"
cp "$id/examples/roc-web-wasm/platform.roc" "$web/"
cp "$id/examples/roc-web-wasm/host/"{build.zig,build.zig.zon} "$web/host/"
cp -R "$id/examples/roc-web-wasm/host/src" "$web/host/"
cp "$id/examples/roc-world/"*.roc "$tree/examples/roc-world/"
for pkg in id-app-primitives id-foundation id-json id-utility-kit; do
  mkdir "$tree/packages/$pkg"
  cp "$id/packages/$pkg/"*.roc "$tree/packages/$pkg/"
done
cp "$id/apps/launchpad/core/"*.roc "$app/core/"
cp main.roc "$app/web/"

(
  cd "$web/host"
  "${ZIG:-zig}" build --release=small
)
raw="$tree/launchpad.wasm"
opt="$tree/launchpad-opt.wasm"
final="$tree/launchpad-final.wasm"
(
  cd "$app/web"
  "$ROC" build --no-cache --opt=size main.roc --target=wasm32 --wasm-memory=8454144 --output="$raw"
)
# Stay inside the metered Wasm profile. Enabling all proposals here can
# introduce GC types and tail calls outside the player ABI.
"$WASM_OPT" -Oz --enable-simd --enable-bulk-memory --enable-sign-ext \
  --enable-nontrapping-float-to-int --enable-multivalue --enable-mutable-globals \
  "$raw" -o "$opt"
"$WASM_TOOLS" strip "$opt" -o "$final"
"$WASM_TOOLS" validate "$final"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget launchpad "$final"
# A private source review needs the object actually linked above. Keep
# it outside the player stage and key it by the exact validated module.
if [[ ${ID_BUILTIN_SOURCES:-} == 1 ]]; then
  checksum="$(sha256sum "$final")"
  mv -- "$web/targets/wasm32/host.wasm" "$PWD/.review-host-${checksum%% *}.wasm"
fi
mv -- "$final" "$output"
