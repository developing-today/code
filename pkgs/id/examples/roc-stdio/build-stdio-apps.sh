#!/usr/bin/env bash
# Build the terminal (stdio) binary of every app with stdio/build.sh, or of
# one shard of them, so test/stdio-contract.py can run what was built.
#
# Usage: build-stdio-apps.sh [--shard K/N]
# The shard is taken over apps with stdio/main.roc in C-locale order, the
# same order and filter test/stdio-contract.py uses, so building and
# checking the same K/N covers the same apps. An app with no stdio/build.sh
# is listed and skipped. Exits 1 when any build fails.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

index=0
count=1
if [[ $# -gt 0 ]]; then
  if [[ $# -ne 2 || $1 != --shard || ! $2 =~ ^([0-9]+)/([1-9][0-9]*)$ ]]; then
    echo "Usage: build-stdio-apps.sh [--shard K/N]" >&2
    exit 2
  fi
  index=${BASH_REMATCH[1]}
  count=${BASH_REMATCH[2]}
  if ((index >= count)); then
    echo "build-stdio-apps.sh: shard K must be below N" >&2
    exit 2
  fi
fi

if [[ ! -f targets/x64musl/libhost.a ]]; then
  bash ./build-host.sh >/dev/null
fi

failed=()
position=0
while IFS= read -r app_id; do
  stdio_dir=../../apps/$app_id/stdio
  if ((position % count == index)); then
    if [[ -f $stdio_dir/build.sh ]]; then
      echo "=== Building $app_id terminal binary ==="
      bash "$stdio_dir/build.sh" || failed+=("$app_id")
    else
      echo "=== Skipping $app_id (no stdio/build.sh) ==="
    fi
  fi
  position=$((position + 1))
done < <(find ../../apps -mindepth 3 -maxdepth 3 -path '../../apps/*/stdio/main.roc' -type f |
  awk -F/ '{print $4}' | LC_ALL=C sort)

if ((${#failed[@]} > 0)); then
  echo "Terminal binary builds failed: ${failed[*]}" >&2
  exit 1
fi
