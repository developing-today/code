#!/usr/bin/env bash
# Contract (#3352): no arguments. Requires the pinned Roc and Zig on PATH
# or as absolute ROC and ZIG paths. Never writes repository targets.
set -euo pipefail
if (( $# )); then
  printf 'test_rebuild_native.sh: unexpected argument %q (takes no arguments)\n' "$1" >&2
  exit 2
fi
# Oracle: two independent native source trees, caches and fresh musl builds
# must yield byte-identical link inputs and exact executable output.
base=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "${scratch}"' EXIT
unset MUSL_PIECES
export ROC_CACHE_DIR="${scratch}/roc-cache"
for run in first second; do
  tree="${scratch}/${run}"
  mkdir -p "${tree}/roc-world/host/src" "${tree}/roc-counter"
  cp "${base}/../roc-native-archive.sh" "${tree}/"
  cp "${base}/"*.roc "${base}/build-native.sh" "${tree}/roc-world/"
  cp "${base}/host/src/"*.zig "${tree}/roc-world/host/src/"
  cp "${base}/../roc-counter/main.roc" "${tree}/roc-counter/"
  ZIG_GLOBAL_CACHE_DIR="${tree}/zig-cache" bash "${tree}/roc-world/build-native.sh"
  # Deliberately warm the second run with the same pure source before
  # producing the recorded executable. Never publish this extra binary.
  if [[ ${run} == second ]]; then
    "${ROC:-roc}" build "${tree}/roc-counter/main.roc" --target=x64musl --output="${tree}/warmup"
  fi
  "${ROC:-roc}" build "${tree}/roc-counter/main.roc" --target=x64musl --no-cache --output="${tree}/counter"
done
for piece in crt1.o libc.a libcompiler_rt.a libzigc.a libhost.a; do
  path="roc-world/targets/x64musl/${piece}"
  cmp "${scratch}/first/${path}" "${scratch}/second/${path}"
done
cmp "${scratch}/first/counter" "${scratch}/second/counter"
echo "PASS: rebuilt x64musl platform inputs and counter match byte for byte"
