#!/usr/bin/env bash
# Usage: roc-check-apps.sh [--jobs N]
#
# Run `roc check` on every app entrypoint (apps/*/*/main.roc) and fail if any
# of them reports an error. roc-test.sh runs the expects of a
# chosen set of apps; this catches an app that stopped compiling anywhere else,
# such as a game whose rules module no longer parses.
#
# Generated sources are refreshed first (packages/id-sprites/Gallery.roc), so
# Pacifism and Sprite Studio check like every other app. Run it inside
# `nix develop` so the pinned Roc toolchain is on PATH.
set -euo pipefail

jobs=8
while [[ $# -gt 0 ]]; do
  case "$1" in
    --jobs)
      if [[ $# -lt 2 || ! "$2" =~ ^[1-9][0-9]*$ ]]; then
        printf 'Usage: roc-check-apps.sh [--jobs N] (--jobs needs a positive whole number)\n' >&2
        exit 2
      fi
      jobs="$2"
      shift 2
      ;;
    *)
      printf 'Usage: roc-check-apps.sh [--jobs N] (unexpected argument %s)\n' "$1" >&2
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

find apps -mindepth 3 -maxdepth 3 -name main.roc -print0 | sort -z |
  xargs -0 -P "$jobs" -I{} bash -c 'check_one "$1"' _ {} >"$results"

failed="$(grep -c '^FAIL ' "$results" || true)"
checked="$(grep -c -E '^(ok|FAIL) ' "$results" || true)"
if [[ "$failed" -ne 0 ]]; then
  awk '/^FAIL /{show=1} /^ok /{show=0} show' "$results"
  printf '%s of %s app entrypoints failed roc check\n' "$failed" "$checked" >&2
  exit 1
fi
printf 'all %s app entrypoints pass roc check\n' "$checked"
