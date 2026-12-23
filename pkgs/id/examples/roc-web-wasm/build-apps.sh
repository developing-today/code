#!/usr/bin/env bash
# Build all packaged Roc apps for the standalone `roc-web-wasm` browser
# platform and stage the resulting `.wasm` modules under `web/apps/`.
#
# Scans `../../apps/*/web/build.sh` automatically (supporting all 41+ apps
# as they are added), or builds only the app IDs passed as arguments.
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

apps=()
if [ "$#" -gt 0 ]; then
  apps=("$@")
else
  while IFS= read -r build_script; do
    app_dir="$(dirname "$(dirname "$build_script")")"
    app_id="$(basename "$app_dir")"
    apps+=("$app_id")
  done < <(find ../../apps -mindepth 3 -maxdepth 3 -path '../../apps/*/web/build.sh' -type f | LC_ALL=C sort)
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
[[ $deadline =~ ^[1-9][0-9]*$ ]] || { echo "Invalid ID_WEB_BUILD_SECONDS" >&2; exit 2; }
timer=$(command -v timeout || command -v gtimeout || true)
if [[ -z $timer && -n ${CI:-} ]]; then
  echo "Install GNU coreutils for bounded CI builds" >&2
  exit 2
fi

build_one() (
  cd "../../apps/$1/web" || exit 1
  if [[ -z $timer ]]; then exec bash ./build.sh; fi
  local started=$SECONDS
  for attempt in 1 2; do
    # Never stage output left by a killed attempt, even on a no-op retry.
    rm -f -- "$1-web.wasm" || exit 1
    "$timer" -k 5s "${deadline}s" bash ./build.sh && exit 0
    status=$?
    case "$status" in
      124|137) echo "Build deadline or kill for $1 (attempt $attempt, limit ${deadline}s, exit $status)" >&2 ;;
      *) exit "$status" ;;
    esac
    # Repeating a long compile would starve the rest of the catalog.
    if (( SECONDS - started >= 300 )); then exit "$status"; fi
  done
  exit "$status"
)

built=0
failed=()
for app in "${apps[@]}"; do
  build_script="../../apps/$app/web/build.sh"
  if [ ! -f "$build_script" ]; then
    echo "=== Skipping $app (no web/build.sh) ==="
    continue
  fi
  echo "=== Building $app for roc-web-wasm ==="
  if build_one "$app"; then
    wasm_out="../../apps/$app/web/${app}-web.wasm"
    if [ -f "$wasm_out" ]; then
      cp "$wasm_out" "web/apps/${app}-web.wasm"
      built=$((built + 1))
    else
      echo "WARN: $app built without producing $wasm_out" >&2
      failed+=("$app")
    fi
  else
    echo "WARN: failed to build $app" >&2
    failed+=("$app")
  fi
done

echo "Staged $built standalone browser WASM module(s) in pkgs/id/examples/roc-web-wasm/web/apps/"
ls -lh web/apps/*.wasm 2>/dev/null || true

if [ "${#failed[@]}" -gt 0 ]; then
  echo "Failed apps (${#failed[@]}): ${failed[*]}" >&2
  exit 1
fi
