#!/usr/bin/env bash
# Usage: roc-check-apps.sh [--jobs N] [--tests] [--changed REF]
#
# Run `roc check` on every app entrypoint (apps/*/*/main.roc) and fail if any
# of them reports an error. roc-test.sh runs the expects of a
# chosen set of apps; this catches an app that stopped compiling anywhere else,
# such as a game whose rules module no longer parses. With --tests it also
# runs `roc test` on every app package (apps/*/game/main.roc and
# apps/*/core/main.roc), which runs those apps' expects and their
# dependencies', and on every shared package's own suite
# (packages/*/tests/package.roc), most of which no other CI job runs.
#
# With --changed REF it checks and tests only what differs from REF and every
# app or package that imports a changed package (scripts/roc_changed_scope.py),
# which is the quick check to dispatch before merging a branch.
#
# Generated sources are refreshed first (packages/id-sprites/Gallery.roc), so
# Pacifism and Sprite Studio check like every other app. Run it inside
# `nix develop` so the pinned Roc toolchain is on PATH.
set -euo pipefail

jobs=8
tests=0
changed=""
while [[ $# -gt 0 ]]; do
  case "$1" in
  --tests)
    tests=1
    shift
    ;;
  --changed)
    if [[ $# -lt 2 || -z $2 ]]; then
      printf 'Usage: roc-check-apps.sh [--jobs N] [--tests] [--changed REF] (--changed needs a git revision)\n' >&2
      exit 2
    fi
    changed="$2"
    shift 2
    ;;
  --jobs)
    if [[ $# -lt 2 || ! $2 =~ ^[1-9][0-9]*$ ]]; then
      printf 'Usage: roc-check-apps.sh [--jobs N] [--tests] [--changed REF] (--jobs needs a positive whole number)\n' >&2
      exit 2
    fi
    jobs="$2"
    shift 2
    ;;
  *)
    printf 'Usage: roc-check-apps.sh [--jobs N] [--tests] [--changed REF] (unexpected argument %s)\n' "$1" >&2
    exit 2
    ;;
  esac
done

cd "$(dirname "${BASH_SOURCE[0]}")/.."
bash packages/id-sprites/ensure-gallery.sh

results="$(mktemp)"
trap 'rm -f -- "$results"' EXIT

check_one() {
  local main="$1" out
  if out="$(timeout 300 roc check "$main" 2>&1)" && grep -q "No errors found" <<<"$out"; then
    printf 'ok %s\n' "$main"
  else
    printf 'FAIL %s\n%s\n' "$main" "$(head -20 <<<"$out")"
  fi
}
export -f check_one

# Print the entrypoints (check) or suites (test) to run, NUL-separated.
targets() {
  if [[ -n $changed ]]; then
    python3 -B scripts/roc_changed_scope.py "$changed" --kind "$1" | tr '\n' '\0'
  elif [[ $1 == check ]]; then
    find apps -mindepth 3 -maxdepth 3 -name main.roc -print0 | sort -z
  else
    {
      find apps -mindepth 3 -maxdepth 3 -name main.roc \( -path 'apps/*/game/main.roc' -o -path 'apps/*/core/main.roc' \) -print0
      find packages -mindepth 3 -maxdepth 3 -path 'packages/*/tests/package.roc' -print0
    } | sort -z
  fi
}

targets check | xargs -0 -r -P "$jobs" -I{} bash -c 'check_one "$1"' _ {} >"$results"

test_one() {
  local main="$1" out cache
  shift
  # Isolate each package's compilation cache (#29667): the pinned nightly
  # can reuse a cached build produced for another app with a different
  # dependency set and then fail expects that pass from scratch (JWT
  # Inspect after a full sweep). A private cache dir per target makes the
  # first run authoritative; the --no-cache retry below stays as backstop.
  cache="$(mktemp -d)"
  if out="$(XDG_CACHE_HOME="$cache" timeout 300 roc test "$@" "$main" 2>&1)" && grep -qE '^All \([0-9]+\) tests passed' <<<"$out"; then
    printf 'ok %s\n' "$main"
  else
    printf 'FAIL %s\n%s\n' "$main" "$(tail -20 <<<"$out")"
  fi
  rm -rf -- "$cache"
}
export -f test_one

if [[ $tests -eq 1 ]]; then
  targets test |
    xargs -0 -r -P "$jobs" -I{} bash -c 'test_one "$1"' _ {} | sed 's/^ok /tested /; s/^FAIL /FAIL test /' >"$results.tests"
  # A package that failed gets one more run on its own with the compilation
  # cache off: the pinned nightly can reuse a cached build from another app
  # and fail expects that pass from scratch (JWT Inspect does this after a
  # full sweep). A pass there is reported as flaky, not as a failure.
  awk '/^FAIL test /{show=1} /^tested /{show=0} !/^FAIL test / && show {next} {print}' "$results.tests" >>"$results"
  for main in $(grep '^FAIL test ' "$results.tests" | cut -d' ' -f3); do
    sed -i "\\#^FAIL test $main\$#d" "$results"
    out="$(test_one "$main" --no-cache)"
    if grep -q '^ok ' <<<"$out"; then
      printf 'flaky %s passed when run alone without the cache\n' "$main" >&2
      printf 'tested %s\n' "$main" >>"$results"
    else
      printf 'FAIL test %s\n%s\n' "$main" "$(tail -n +2 <<<"$out")" >>"$results"
    fi
  done
  rm -f -- "$results.tests"
fi

failed="$(grep -c '^FAIL ' "$results" || true)"
checked="$(grep -c -E '^(ok|FAIL) [^t]' "$results" || true)"
tested="$(grep -c -E '^(tested|FAIL test) ' "$results" || true)"
if [[ $failed -ne 0 ]]; then
  awk '/^FAIL /{show=1} /^(ok|tested) /{show=0} show' "$results"
  printf '%s failures across %s checked entrypoints and %s tested packages\n' "$failed" "$checked" "$tested" >&2
  exit 1
fi
printf 'all %s app entrypoints pass roc check' "$checked"
if [[ $tests -eq 1 ]]; then printf ' and all %s app and shared packages pass roc test' "$tested"; fi
printf '\n'
