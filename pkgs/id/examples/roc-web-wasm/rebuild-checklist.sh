#!/usr/bin/env bash
# Rebuild the owned Checklist in independent roots. Accept only byte-for-byte
# identity of the platform input and final browser module. Requires GNU/Linux
# build tools, pinned Roc and Zig, wasm-opt, wasm-tools and sha256sum.
# ABI reference: ./platform.roc, ./ABI.md, 14 web_* exports, linear memory,
# web_abi_version() -> 1. Does not build the roc-world plaza_* host.
set -euo pipefail
if (( $# > 1 )); then
  echo "Usage: rebuild-checklist.sh [NEW_OUTPUT_DIRECTORY]" >&2
  exit 2
fi
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
unset ID_WASM_BUDGET_WARN ROC_WASM_BUDGET_BYTES
export LC_ALL=C
export BINARYEN_CORES=1
for run in cold second-root; do
  tree="$scratch/$run"
  web="$tree/examples/roc-web-wasm"
  mkdir -p "$web/host" "$tree/examples/roc-world" "$tree/apps/checklist/web" "$tree/apps/checklist/core" "$tree/packages" "$tree/nix"
  cp "$root/nix/roc-version" "$tree/nix/"
  cp "$root/examples/"{roc-toolchain.sh,wasm-size-budget.sh,wasm-size-budgets.txt} "$tree/examples/"
  cp "$root/examples/roc-world/"*.roc "$tree/examples/roc-world/"
  cp "$root/examples/roc-web-wasm/platform.roc" "$web/"
  cp "$root/examples/roc-web-wasm/host/"{build.zig,build.zig.zon} "$web/host/"
  cp -R "$root/examples/roc-web-wasm/host/src" "$web/host/"
  for pkg in id-calendar-recurrence id-sync; do
    mkdir "$tree/packages/$pkg"
    cp "$root/packages/$pkg/"*.roc "$tree/packages/$pkg/"
  done
  cp "$root/apps/checklist/core/"*.roc "$tree/apps/checklist/core/"
  cp "$root/apps/checklist/web/"{main.roc,build.sh} "$tree/apps/checklist/web/"
  export ZIG_GLOBAL_CACHE_DIR="$tree/zig-cache"
  export ROC_CACHE_DIR="$tree/roc-cache"
  # The default debug object records an absolute source root. Compile a
  # release object directly. Stripping a linked app cannot fix an input ID.
  (cd "$web/host" && "${ZIG:-zig}" build --release=small)
  if [[ $run == second-root ]]; then
    # Exercise a populated cache before the build whose bytes we compare.
    (cd "$tree/apps/checklist/web" && "${ROC:-roc}" build main.roc --target=wasm32 --wasm-memory=8454144 --output=warmup.wasm)
  fi
  bash "$tree/apps/checklist/web/build.sh"
done
host=examples/roc-web-wasm/targets/wasm32/host.wasm
app=apps/checklist/web/checklist-web.wasm
for path in "$host" "$app"; do
  cmp "$scratch/cold/$path" "$scratch/second-root/$path"
done
(cd "$scratch/cold" && sha256sum "$host" "$app")
if (( $# == 1 )); then
  mkdir -- "$1"
  cp "$scratch/cold/$host" "$scratch/cold/$app" "$1/"
fi
echo "PASS: Checklist browser host and app match byte for byte"
