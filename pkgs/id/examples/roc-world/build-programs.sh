#!/usr/bin/env bash
# Build the world program of every app with program/build.sh, or of one
# shard of them, so test/world-contract.mjs can check what was built.
#
# Usage: build-programs.sh [--shard K/N]
# The shard is taken over apps with program/main.roc in C-locale order,
# the same order and filter test/world-contract.mjs uses, so building and
# checking the same K/N covers the same apps. An app whose program has no
# build.sh is listed and skipped. Exits 1 when any build fails.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

index=0
count=1
if [[ $# -gt 0 ]]; then
  if [[ $# -ne 2 || $1 != --shard || ! $2 =~ ^([0-9]+)/([1-9][0-9]*)$ ]]; then
    echo "Usage: build-programs.sh [--shard K/N]" >&2
    exit 2
  fi
  index=${BASH_REMATCH[1]}
  count=${BASH_REMATCH[2]}
  if ((index >= count)); then
    echo "build-programs.sh: shard K must be below N" >&2
    exit 2
  fi
fi

if [[ ! -f targets/wasm32/host.wasm ]]; then
  bash ./build-host.sh >/dev/null
fi

failed=()
position=0
while IFS= read -r app_id; do
  program_dir=../../apps/$app_id/program
  if ((position % count == index)); then
    if [[ -f $program_dir/build.sh ]]; then
      echo "=== Building $app_id world program ==="
      bash "$program_dir/build.sh" || failed+=("$app_id")
    else
      echo "=== Skipping $app_id (no program/build.sh) ==="
    fi
  fi
  position=$((position + 1))
done < <(find ../../apps -mindepth 3 -maxdepth 3 -path '../../apps/*/program/main.roc' -type f |
  awk -F/ '{print $4}' | LC_ALL=C sort)

if ((${#failed[@]} > 0)); then
  echo "World program builds failed: ${failed[*]}" >&2
  exit 1
fi
