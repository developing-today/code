#!/usr/bin/env bash
# Build all packaged Roc apps for the standalone `roc-web-wasm` browser
# platform and stage the resulting `.wasm` modules under `web/apps/`.
#
# Scans `../../apps/*/web/build.sh` automatically (supporting all 41+ apps
# as they are added), or builds only the app IDs passed as arguments.
# Builds run ID_WEB_BUILD_JOBS at a time (default: the number of CPUs).
# With --shard K/N it builds every Nth app from the Kth, as CI's catalog
# shards do.
#
# ABI reference: staged `.wasm` modules target `./platform.roc` and `./ABI.md`
# (`web_*` ABI v1, 14 exports + linear memory, `web_abi_version() -> 1`) linked
# against `./targets/wasm32/host.wasm` (built via `./build-host.sh`); distinct
# from the multiplayer `plaza_*` ABI v1 in `../roc-world/ABI.md`.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

mkdir -p web/apps

if [ ! -f targets/wasm32/host.wasm ]; then
  bash ./build-host.sh >/dev/null
fi

index=0
count=1
if [[ ${1:-} == --shard ]]; then
  if [[ $# -ne 2 || ! $2 =~ ^([0-9]+)/([1-9][0-9]*)$ ]]; then
    echo "Usage: build-apps.sh [--shard K/N | APP...]" >&2
    exit 2
  fi
  index=${BASH_REMATCH[1]}
  count=${BASH_REMATCH[2]}
  if ((index >= count)); then
    echo "build-apps.sh: shard K must be below N" >&2
    exit 2
  fi
  shift 2
fi

apps=()
if [ "$#" -gt 0 ]; then
  apps=("$@")
else
  # Every app with a web/ directory in C-locale order, the same order and
  # filter test/web-contract.mjs uses, so building and checking the same
  # K/N covers the same apps. One without web/build.sh is skipped below.
  position=0
  while IFS= read -r app_id; do
    if ((position % count == index)); then apps+=("$app_id"); fi
    position=$((position + 1))
  done < <(find ../../apps -mindepth 2 -maxdepth 2 -path '../../apps/*/web' -type d |
    awk -F/ '{print $4}' | LC_ALL=C sort)
fi
if [ "${#apps[@]}" -eq 0 ]; then
  echo "No apps with web/build.sh found under ../../apps/" >&2
  exit 1
fi

# A blocked compiler must not consume the entire catalog job. GNU timeout
# terminates the build process group, including the compiler and optimizer.
# The full Abyss Ledger release build has taken 33 minutes on hosted
# runners (#28909). Allow slower runners and bound long attempts separately.
deadline=${ID_WEB_BUILD_SECONDS:-3600}
[[ $deadline =~ ^[1-9][0-9]*$ ]] || {
  echo "Invalid ID_WEB_BUILD_SECONDS" >&2
  exit 2
}
timer=$(command -v timeout || command -v gtimeout || true)
if [[ -z $timer && -n ${CI:-} ]]; then
  echo "Install GNU coreutils for bounded CI builds" >&2
  exit 2
fi

# A warm compiler cache can change the resulting Wasm for the same
# sources. Isolate each attempt, including timeout and serial retries.
# An app may still check and compile against its own cache in one attempt.
compile_attempt() (
  local cache
  cache=$(mktemp -d "$logs/roc.XXXXXXXX") || exit 1
  trap 'rm -rf -- "$cache"' EXIT
  export ROC_CACHE_DIR="$cache"
  "$@"
)

build_one() (
  cd "../../apps/$1/web" || exit 1
  if [[ -z $timer ]]; then
    rm -f -- "$1-web.wasm" || exit 1
    compile_attempt bash ./build.sh
    exit $?
  fi
  local started=$SECONDS
  for attempt in 1 2; do
    # Never stage output left by a killed attempt, even on a no-op retry.
    rm -f -- "$1-web.wasm" || exit 1
    compile_attempt "$timer" -k 5s "${deadline}s" bash ./build.sh && exit 0
    status=$?
    case "$status" in
    124 | 137) echo "Build deadline or kill for $1 (attempt $attempt, limit ${deadline}s, exit $status)" >&2 ;;
    *) exit "$status" ;;
    esac
    # Repeating a long compile would starve the rest of the catalog.
    if ((SECONDS - started >= 300)); then exit "$status"; fi
  done
  exit "$status"
)

# Each app writes to its own web directory and a temporary Roc cache.
# A serial catalog of 377 apps no longer fits the hosted CI job.
jobs=${ID_WEB_BUILD_JOBS:-$(nproc 2>/dev/null || echo 2)}
[[ $jobs =~ ^[1-9][0-9]*$ ]] || {
  echo "Invalid ID_WEB_BUILD_JOBS" >&2
  exit 2
}
logs=$(mktemp -d)
logs=$(cd "$logs" && pwd -P)
trap 'rm -rf "$logs"' EXIT

stage_one() {
  local app=$1 wasm_out="../../apps/$1/web/$1-web.wasm"
  local ok=0
  if build_one "$app" >"$logs/$app.log" 2>&1; then
    ok=1
  elif grep -q "error FileNotFound but did not say why" "$logs/$app.log"; then
    # Under a full parallel catalog the compiler now and then stops with an
    # unexplained FileNotFound on an uncached app that builds cleanly alone.
    # Such an app is built again once the parallel builds are done.
    echo retry >"$logs/$app.status"
    echo "=== Deferred $app after the compiler's unexplained FileNotFound ==="
    return
  fi
  if ((ok)); then
    if [ -f "$wasm_out" ]; then
      cp "$wasm_out" "web/apps/${app}-web.wasm"
      echo ok >"$logs/$app.status"
    else
      echo "WARN: $app built without producing $wasm_out" >>"$logs/$app.log"
      echo failed >"$logs/$app.status"
    fi
  else
    echo "WARN: failed to build $app" >>"$logs/$app.log"
    echo failed >"$logs/$app.status"
  fi
  echo "=== Built $app for roc-web-wasm ($(cat "$logs/$app.status")) ==="
}

stage_one_again() {
  local app=$1 wasm_out="../../apps/$1/web/$1-web.wasm"
  if build_one "$app" >>"$logs/$app.log" 2>&1 && [ -f "$wasm_out" ]; then
    cp "$wasm_out" "web/apps/${app}-web.wasm"
    echo ok >"$logs/$app.status"
  else
    echo "WARN: failed to build $app" >>"$logs/$app.log"
    echo failed >"$logs/$app.status"
  fi
  echo "=== Built $app for roc-web-wasm on its own ($(cat "$logs/$app.status")) ==="
}

queued=()
running=0
for app in "${apps[@]}"; do
  build_script="../../apps/$app/web/build.sh"
  if [ ! -f "$build_script" ]; then
    echo "=== Skipping $app (no web/build.sh) ==="
    continue
  fi
  queued+=("$app")
  if ((running >= jobs)); then
    wait -n || true
    running=$((running - 1))
  fi
  stage_one "$app" &
  running=$((running + 1))
done
wait || true

for app in "${queued[@]}"; do
  if [[ $(cat "$logs/$app.status" 2>/dev/null) == retry ]]; then
    echo "=== Retrying $app on its own ===" >>"$logs/$app.log"
    stage_one_again "$app"
  fi
done

built=0
failed=()
for app in "${queued[@]}"; do
  if [[ $(cat "$logs/$app.status" 2>/dev/null) == ok ]]; then
    built=$((built + 1))
  else
    echo "=== Log for $app ===" >&2
    cat "$logs/$app.log" >&2 2>/dev/null || true
    failed+=("$app")
  fi
done

# A successful build's log is otherwise dropped, so show its size warning.
for app in "${queued[@]}"; do
  while IFS= read -r warning; do
    echo "${GITHUB_ACTIONS:+::warning::}$warning"
  done < <(grep -h '^WASM size budget warning: ' "$logs/$app.log" 2>/dev/null | sort -u)
done

echo "Staged $built standalone browser WASM module(s) in pkgs/id/examples/roc-web-wasm/web/apps/"
ls -lh web/apps/*.wasm 2>/dev/null || true

if [ "${#failed[@]}" -gt 0 ]; then
  echo "Failed apps (${#failed[@]}): ${failed[*]}" >&2
  exit 1
fi
