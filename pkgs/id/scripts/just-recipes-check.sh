#!/usr/bin/env bash
set -euo pipefail

usage() {
  printf 'usage: %s\n' "$(basename "$0")" >&2
}

if [[ $# -ne 0 ]]; then
  printf '%s: unexpected argument: %s\n' "$(basename "$0")" "$1" >&2
  usage
  exit 2
fi

# Anchor to this script's own tree: `just --dump` and the committed
# just-recipes.json are only meaningful for the pkgs/id justfile, so
# resolve them there regardless of the caller's CWD (the convention
# rebuild-roc-examples.sh and roc-test.sh already follow). Without
# this, invoking the script by path from elsewhere either dies on a
# missing CWD-relative file or - worse - certifies whatever
# just-recipes.json the CWD happens to hold (#6957).
# Resolve symlinks before anchoring (#23921): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would run/certify the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  echo "error: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 1
fi
cd "$(dirname "$script_path")/.."
# Refuse a non-regular committed registry before reading it: a FIFO
# would hang the projection, a symlink could certify another tree's
# file (#23824).
if [[ ! -f just-recipes.json || -L just-recipes.json ]]; then
  echo "error: just-recipes.json is missing or not a regular file" >&2
  exit 1
fi
# Duplicate JSON keys silently last-win in jq, and jq streams multiple
# JSON values without complaint; reject both so a second "recipes"
# object (or a trailing second document) cannot discard the first
# (#23824 committed side, #23893 fresh side).
validate_json() { # file, label
  python3 -I -c '
import json, sys
def hook(pairs):
    keys = [k for k, _ in pairs]
    if len(keys) != len(set(keys)):
        raise ValueError("duplicate key")
    return dict(pairs)
try:
    with open(sys.argv[1]) as fh:
        json.load(fh, object_pairs_hook=hook)
except Exception as exc:
    print(f"error: {sys.argv[2]}: {exc}", file=sys.stderr)
    sys.exit(1)
' "$1" "$2"
}
if ! validate_json just-recipes.json just-recipes.json; then
  exit 1
fi
tmp="$(mktemp -d)"
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "error: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp"' EXIT
just --dump --dump-format json >"$tmp/fresh.json"
if ! validate_json "$tmp/fresh.json" "fresh just --dump output"; then
  exit 1
fi
# Compare semantic fields only: recipe presence, doc, parameters,
# dependencies and the private flag, plus alias targets. The top-level
# `source` is an absolute path from the generating machine and recipe
# bodies serialise differently between just versions (the `bench`
# nesting, #2729), so both are projected out — a byte diff would
# false-positive forever.
project() {
  jq -S '{recipes: (.recipes | to_entries | map({key, value: {doc: .value.doc, parameters: .value.parameters, dependencies: .value.dependencies, private: (.value.private // false)}}) | from_entries), aliases: ((.aliases // {}) | to_entries | map({key, value: .value.target}) | from_entries)}' "$1"
}
# Project separately: failures inside process substitutions are otherwise hidden
# by diff's exit status and can incorrectly report a match.
project just-recipes.json >"$tmp/committed.json"
project "$tmp/fresh.json" >"$tmp/projected.json"
# An empty recipe set on either side is vacuous, not a match (#23824).
for side in committed projected; do
  count="$(jq '.recipes | length' "$tmp/$side.json")"
  if [[ $count -eq 0 ]]; then
    label=committed
    [[ $side == projected ]] && label=fresh
    echo "error: $label just-recipes projection has zero recipes — refusing to certify an empty recipe set" >&2
    exit 1
  fi
done
if ! diff "$tmp/committed.json" "$tmp/projected.json"; then
  echo "error: just-recipes.json has drifted from the justfile — run 'just lockfiles' and commit the result" >&2
  exit 1
fi
echo "✓ just-recipes.json matches the justfile"
