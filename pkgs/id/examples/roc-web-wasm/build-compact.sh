#!/usr/bin/env bash
# Usage: build-compact.sh <app-id>
# Accept exactly one of the core or game IDs in the case below. Each row
# includes its transitive Roc packages so missing dependencies fail closed.
set -euo pipefail
if (( $# != 1 )); then
  printf 'Expected one compact app ID, got %s\n' "$*" >&2
  exit 2
fi
slug=$1
source_dir=core
case "$slug" in
fifteen-puzzle | whiteboard) packages=() ;;
file-explorer) packages=(id-layout) ;;
race-pace-splits) packages=(id-app-kit id-foundation id-utility-kit) ;;
drive-time | pet-feeding-calc) packages=(id-app-kit id-foundation id-portions id-utility-kit) ;;
boids-flock)
  source_dir=game
  packages=(id-rng)
  ;;
brass-lantern-if)
  source_dir=game
  packages=(id-brass-lantern)
  ;;
core-arena)
  source_dir=game
  packages=(id-foundation id-replay-overlay id-roguelike)
  ;;
dragon-inn-door)
  source_dir=game
  packages=(id-dragon-inn id-economy id-foundation id-json id-midway-kit id-rpg-core)
  ;;
fillomino)
  source_dir=game
  packages=()
  ;;
*)
  printf 'Unknown compact app ID: %s\n' "$slug" >&2
  exit 2
  ;;
esac
self="$(readlink -f -- "${BASH_SOURCE[0]}")"
id="$(cd "$(dirname "$self")/../.." && pwd -P)"
cd "$id/apps/$slug/web"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
output="$PWD/$slug-web.wasm"
tree="$(mktemp -d)"
trap 'rm -rf -- "$tree"' EXIT
export LC_ALL=C BINARYEN_CORES=1
export ZIG_GLOBAL_CACHE_DIR="$tree/zig-cache"

# Keep a compact, path-independent ABI host and package tree private to
# this app. A browser shard may be building from the shared host in
# parallel; never replace that host or reuse another app's Roc cache.
web="$tree/examples/roc-web-wasm"
app="$tree/apps/$slug"
mkdir -p "$web/host" "$tree/examples/roc-world" "$app/$source_dir" "$app/web"
cp "$id/examples/roc-web-wasm/platform.roc" "$web/"
cp "$id/examples/roc-web-wasm/host/"{build.zig,build.zig.zon} "$web/host/"
cp -R "$id/examples/roc-web-wasm/host/src" "$web/host/"
cp "$id/examples/roc-world/"*.roc "$tree/examples/roc-world/"
for pkg in "${packages[@]}"; do
  mkdir -p "$tree/packages/$pkg"
  cp "$id/packages/$pkg/"*.roc "$tree/packages/$pkg/"
done
cp "$id/apps/$slug/$source_dir/"*.roc "$app/$source_dir/"
cp main.roc "$app/web/"

(
  cd "$web/host"
  "${ZIG:-zig}" build --release=small
)
raw="$tree/raw.wasm"
opt="$tree/opt.wasm"
final="$tree/final.wasm"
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
wasm_size_budget "$slug" "$final"
# A private source review needs the object actually linked above. Keep
# it outside the player stage and key it by the exact validated module.
if [[ ${ID_BUILTIN_SOURCES:-} == 1 ]]; then
  checksum="$(sha256sum "$final")"
  mv -- "$web/targets/wasm32/host.wasm" "$PWD/.review-host-${checksum%% *}.wasm"
fi
mv -- "$final" "$output"
