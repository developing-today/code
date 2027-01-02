#!/usr/bin/env bash
# Rebuild a selected first-party app in independent roots. Accept only byte-for-byte
# identity of the platform input and final browser module. Requires GNU/Linux
# build tools, pinned Roc and Zig, wasm-opt, wasm-tools and sha256sum.
# ABI reference: ./platform.roc, ./ABI.md, 14 web_* exports, linear memory,
# web_abi_version() -> 1. Does not build the roc-world plaza_* host.
set -euo pipefail
usage() {
  echo "Usage: rebuild-owned.sh {checklist|core-graph|connect-four|notes-wall|asteroids|space-invaders} [NEW_OUTPUT_DIRECTORY]" >&2
  exit 2
}
(($# == 1 || $# == 2)) || usage
id=$1
shift
source_dir=core
folder="apps/$id"
case "$id" in
checklist) packages=(id-app-primitives id-calendar-recurrence id-foundation id-json id-productivity-api id-sync id-ui-widgets) ;;
core-graph) packages=(id-app-kit id-app-primitives id-foundation id-graph id-hash id-json id-transclude) ;;
connect-four)
  source_dir=game
  packages=(id-app-primitives id-foundation id-graph id-hash id-json id-sim-sdk)
  ;;
notes-wall)
  folder="examples/tutorials/notes-wall"
  packages=()
  ;;
asteroids)
  source_dir=game
  packages=(id-app-primitives id-foundation id-graph id-hash id-json id-rng id-sim-sdk)
  ;;
space-invaders)
  source_dir=game
  packages=(id-app-primitives id-foundation id-json)
  ;;
*) usage ;;
esac
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
unset ID_WASM_BUDGET_WARN ROC_WASM_BUDGET_BYTES
export LC_ALL=C
export BINARYEN_CORES=1
for run in cold second-root; do
  tree="$scratch/$run"
  web="$tree/examples/roc-web-wasm"
  mkdir -p "$web/host" "$tree/examples/roc-world" "$tree/$folder/web" "$tree/$folder/$source_dir" "$tree/packages" "$tree/nix"
  cp "$root/nix/roc-version" "$tree/nix/"
  cp "$root/examples/"{roc-toolchain.sh,wasm-size-budget.sh,wasm-size-budgets.txt} "$tree/examples/"
  cp "$root/examples/roc-world/"*.roc "$tree/examples/roc-world/"
  cp "$root/examples/roc-web-wasm/platform.roc" "$web/"
  cp "$root/examples/roc-web-wasm/host/"{build.zig,build.zig.zon} "$web/host/"
  cp -R "$root/examples/roc-web-wasm/host/src" "$web/host/"
  for pkg in "${packages[@]}"; do
    mkdir "$tree/packages/$pkg"
    cp "$root/packages/$pkg/"*.roc "$tree/packages/$pkg/"
  done
  cp "$root/$folder/$source_dir/"*.roc "$tree/$folder/$source_dir/"
  cp "$root/$folder/web/"{main.roc,build.sh} "$tree/$folder/web/"
  export ZIG_GLOBAL_CACHE_DIR="$tree/zig-cache"
  export ROC_CACHE_DIR="$tree/roc-cache"
  # The default debug object records an absolute source root. Compile a
  # release object directly. Stripping a linked app cannot fix an input ID.
  (cd "$web/host" && "${ZIG:-zig}" build --release=small)
  if [[ $run == second-root ]]; then
    # Exercise a populated cache before the build whose bytes we compare.
    (cd "$tree/$folder/web" && "${ROC:-roc}" build main.roc --target=wasm32 --wasm-memory=8454144 --output=warmup.wasm)
  fi
  bash "$tree/$folder/web/build.sh"
done
host=examples/roc-web-wasm/targets/wasm32/host.wasm
app="$folder/web/$id-web.wasm"
for path in "$host" "$app"; do
  cmp "$scratch/cold/$path" "$scratch/second-root/$path"
done
(cd "$scratch/cold" && sha256sum "$host" "$app")
if (($# == 1)); then
  mkdir -- "$1"
  cp "$scratch/cold/$host" "$scratch/cold/$app" "$1/"
fi
echo "PASS: $id browser host and app match byte for byte"
