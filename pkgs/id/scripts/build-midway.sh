#!/usr/bin/env bash
# Usage: build-midway.sh <path to an app's web, program or stdio directory>
# The path must resolve inside this script's own tree
# (<pkgs/id>/apps/<id>/{web,program,stdio}); traversal or foreign
# apps/ paths are refused before anything is sourced (#23896).
set -euo pipefail
if [[ $# != 1 ]]; then
  printf 'Expected one apps/<id>/{web,program,stdio} path, got %s\n' "$*" >&2
  exit 2
fi
# Resolve the script file itself first (#24011): pwd -P resolves
# symlinked directories but not a symlinked script file, so a
# symlinked invocation anchored id_root (and the sourced
# roc-toolchain.sh) to a decoy tree beside the link.
self="$(readlink -f -- "${BASH_SOURCE[0]}")" || self=""
if [[ -z $self || ! -f $self ]]; then
  printf 'Cannot resolve script path %s\n' "${BASH_SOURCE[0]}" >&2
  exit 2
fi
script_dir="$(dirname "$self")"
id_root="$(cd "$script_dir/.." && pwd -P)"
if [[ ! -d $1 ]]; then
  printf 'Expected one apps/<id>/{web,program,stdio} path, got %s\n' "$1" >&2
  exit 2
fi
# Canonicalize (resolving .. and symlinks) and require the result to
# be exactly $id_root/apps/<id>/<host>: a bare regex accepted
# ../apps/foo/web and /tmp/evil/apps/foo/web, after which the
# relative source below executed another tree's roc-toolchain.sh.
app_dir="$(cd "$1" && pwd -P)"
if [[ $app_dir != "$id_root"/apps/* ]]; then
  printf 'Refusing path outside %s/apps: %s\n' "$id_root" "$1" >&2
  exit 2
fi
rel="${app_dir#"$id_root"/apps/}"
if [[ ! $rel =~ ^([a-z0-9-]+)/(web|program|stdio)$ ]]; then
  printf 'Expected one apps/<id>/{web,program,stdio} path, got %s\n' "$1" >&2
  exit 2
fi
id=${BASH_REMATCH[1]}
target=${BASH_REMATCH[2]}
cd "$app_dir"
export ROC="${ROC:-roc}"
# The pinned nightly can segfault, or build wrong code, when it reuses a
# cached build: Sonar Hunt's stdio binary builds once and then crashes the
# compiler on every rebuild (#29667). Every build here starts cold.
source "$id_root/examples/roc-toolchain.sh"
# id-sprites' Gallery module is generated, not checked in. An app that
# imports the package (from any of its entry points or shared modules)
# needs it before any of its targets builds.
if grep -qs 'packages/id-sprites/package.roc' ../*/main.roc; then
  bash "$id_root/packages/id-sprites/ensure-gallery.sh"
fi
case "$target" in
web)
  platform=roc-web-wasm
  out="$id-web.wasm"
  ;;
program)
  platform=roc-world
  out="$id.wasm"
  ;;
stdio)
  if [[ ! -f $id_root/examples/roc-stdio/targets/x64musl/libhost.a ]]; then
    bash "$id_root/examples/roc-stdio/build-host.sh"
  fi
  # Three large games stall or crash LLVM here too (#32247): use the
  # dev backend, as their web and world modules do.
  stdio_compiler=()
  case "$id" in
  abyss-ledger | bloodline-ascent | star-sector-bbs) stdio_compiler=(--opt=dev) ;;
  esac
  exec "$ROC" build --no-cache main.roc --target=x64musl "${stdio_compiler[@]}" --output="$id-stdio"
  ;;
esac
if [[ ! -f $id_root/examples/$platform/targets/wasm32/host.wasm ]]; then
  bash "$id_root/examples/$platform/build-host.sh"
fi
# Large generated functions can take hours in LLVM or exhaust the runner in
# Binaryen -Os. The dev backend needs local simplification before validation.
# Abyss Ledger exceeds the 129-page default at link time. Reserve headroom
# only for this guest, including its larger dev-backend data section.
# Ghost Armada's web module needs 8,454,608 bytes. Add one 64 KiB page.
memory=8454144
# Its world program needs 8,463,744 bytes, so it gets the same page.
if [[ ($target == web || $target == program) && $id == ghost-armada ]]; then memory=8519680; fi
if [[ $id == abyss-ledger ]]; then memory=9437184; fi
compiler=()
passes=(-Os)
features=(--all-features)
# Bloodline Ascent also needs the dev backend. The pinned LLVM build segfaults.
# Their world programs stall LLVM too (#32247).
case "$target/$id" in
web/abyss-ledger | web/bloodline-ascent | web/deck-delver | web/star-sector-bbs | web/chomper-maze | program/abyss-ledger | program/bloodline-ascent | program/star-sector-bbs)
  compiler=(--opt=dev)
  passes=(--remove-unused-module-elements --simplify-locals --vacuum --reorder-locals)
  ;;
# Fit these browser guests under their original size limits (#34959).
# As in connect-four, restrict -Oz to the metered player's numeric and
# memory features. Enabling every proposal can introduce GC or tail calls.
web/boids-flock | web/brass-lantern-if | web/core-arena | web/dragon-inn-door | \
  web/drive-time | web/fifteen-puzzle | web/file-explorer | web/fillomino | \
  web/lounge | web/pet-feeding-calc | web/power-cost | web/race-pace-splits | web/whiteboard)
  passes=(-Oz)
  features=(--enable-simd --enable-bulk-memory --enable-sign-ext
    --enable-nontrapping-float-to-int --enable-multivalue --enable-mutable-globals)
  ;;
esac
# Reduce the large dev module without the full -Os pipeline.
if [[ ($target == web || $target == program) && ($id == abyss-ledger || $id == bloodline-ascent) ]]; then
  passes+=(--precompute --optimize-instructions --simplify-locals --vacuum --coalesce-locals --reorder-locals --remove-unused-module-elements)
fi
"$ROC" build --no-cache main.roc --target=wasm32 --wasm-memory="$memory" "${compiler[@]}" --output="$out"
echo "Optimizing $out ($(wc -c <"$out") bytes) with ${passes[*]}"
"${WASM_OPT:-wasm-opt}" "${passes[@]}" "${features[@]}" "$out" -o "$out.opt"
"${WASM_TOOLS:-wasm-tools}" strip "$out.opt" -o "$out"
rm -f "$out.opt"
"${WASM_TOOLS:-wasm-tools}" validate "$out"
if [[ $target == web ]]; then
  source "$id_root/examples/wasm-size-budget.sh"
  wasm_size_budget "$id" "$out"
fi
