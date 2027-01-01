#!/usr/bin/env bash
# Usage: roc-web-tests.sh [--no-build] [--shard K/N | APP...]
#
# Run every app's own browser-module test (apps/<app>/test-web.mjs) against
# its freshly built apps/<app>/web/<app>-web.wasm, and fail if any of them
# fails. Each of those tests drives the real module through the web ABI and
# compares it with the app's reference model, so a game whose rules change
# without its test shows up here instead of going unseen. With no APP it
# runs every app that has a test-web.mjs. The modules are built with
# examples/roc-web-wasm/build-apps.sh (ID_WEB_BUILD_JOBS at a time) unless
# --no-build says they already are. --shard K/N takes the same apps, in the
# same order, as build-apps.sh --shard K/N, keeping those with a test, so a
# CI catalog shard can test the modules it just built. Run it inside
# `nix develop`.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

usage() {
  echo "Usage: roc-web-tests.sh [--no-build] [--shard K/N | APP...]" >&2
  exit 2
}
build=1
shard=""
apps=()
while [[ $# -gt 0 ]]; do
  case "$1" in
  --no-build) build=0 ;;
  --shard)
    [[ $# -ge 2 && $2 =~ ^([0-9]+)/([1-9][0-9]*)$ ]] || usage
    ((BASH_REMATCH[1] < BASH_REMATCH[2])) || usage
    shard=$2
    shift
    ;;
  -*) usage ;;
  *) apps+=("$1") ;;
  esac
  shift
done
if [[ -n $shard && ${#apps[@]} -gt 0 ]]; then usage; fi
if [[ ${#apps[@]} -eq 0 ]]; then
  index=${shard%/*} count=${shard#*/}
  [[ -n $shard ]] || index=0 count=1
  position=0
  while IFS= read -r app; do
    if ((position % count == index)) && [[ -f apps/$app/test-web.mjs ]]; then apps+=("$app"); fi
    position=$((position + 1))
  done < <(find apps -mindepth 3 -maxdepth 3 -path 'apps/*/web/main.roc' -type f | awk -F/ '{print $2}' | LC_ALL=C sort)
fi
if [[ ${#apps[@]} -eq 0 ]]; then
  echo "web tests: no app in this selection has a test-web.mjs"
  exit 0
fi
for app in "${apps[@]}"; do
  [[ -f "apps/$app/test-web.mjs" ]] || {
    echo "no apps/$app/test-web.mjs" >&2
    exit 2
  }
done

if ((build)); then
  bash examples/roc-web-wasm/build-apps.sh "${apps[@]}"
fi

passed=0
failed=()
for app in "${apps[@]}"; do
  if [[ ! -s "apps/$app/web/$app-web.wasm" ]]; then
    echo "FAIL $app: apps/$app/web/$app-web.wasm was not built"
    failed+=("$app")
  elif out=$(node "apps/$app/test-web.mjs" 2>&1); then
    passed=$((passed + 1))
  else
    echo "FAIL $app:"
    printf '%s\n' "$out" | grep -m1 -E "^\s+at .*apps/$app/test-web\.mjs:" | sed 's/^ */  where: /' || true
    printf '%s\n' "$out" | grep -vE '^\s+at ' | tail -12 | sed 's/^/  /'
    failed+=("$app")
  fi
done
echo "web tests: $passed passed, ${#failed[@]} failed"
if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then
  {
    echo "### Per-app web tests${shard:+ (shard $shard)}"
    echo "$passed passed, ${#failed[@]} failed${failed[*]:+: ${failed[*]}}"
  } >>"$GITHUB_STEP_SUMMARY"
fi
if [[ ${#failed[@]} -gt 0 ]]; then
  echo "failed: ${failed[*]}"
  exit 1
fi
