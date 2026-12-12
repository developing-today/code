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
# just-recipes.json are only meaningful for the root justfile, so
# resolve them there regardless of the caller's CWD. Without this,
# invoking the script by path from elsewhere either dies on a missing
# CWD-relative file or - worse - certifies whatever just-recipes.json
# the CWD happens to hold (the pkgs/id guard's #6957 lesson, applied
# to the root file under #8029).
# Resolve the script file itself first (#24009): dirname of the
# invocation path + logical cd anchors to a symlink's tree, so a
# symlinked checker would certify a decoy justfile/json pair beside
# the link. Fail closed if the real script cannot be resolved.
self="$(readlink -f -- "${BASH_SOURCE[0]}")" || self=""
if [[ -z $self || ! -f $self ]]; then
  echo "error: cannot resolve script path ${BASH_SOURCE[0]} — refusing to certify" >&2
  exit 1
fi
cd "$(dirname "$self")/.."
# A FIFO/directory/missing committed file must be refused by name,
# not hang in the jq projection (#23804).
if [[ ! -f just-recipes.json ]]; then
  echo "error: just-recipes.json is not a regular file — refusing to certify" >&2
  exit 1
fi
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
just --dump --dump-format json >"$tmp/fresh.json"
# Compare semantic fields only: recipe presence, doc, parameters,
# dependencies and the private flag, plus alias targets. The top-level
# `source` is an absolute path from the generating machine and recipe
# bodies serialise differently between just versions, so both are
# projected out — a byte diff would false-positive forever (the same
# projection as pkgs/id/scripts/just-recipes-check.sh, #2729).
project() {
  # Shape + vacuity gate (#23804): a misshapen document or zero
  # recipes must fail by name, never certify an empty match.
  jq -S 'if type != "object" then error("top level is not an object")
    elif (.recipes | type) != "object" then error("recipes is not an object")
    elif (.recipes | length) == 0 then error("zero recipes (vacuous)")
    elif ((.aliases // {}) | type) != "object" then error("aliases is not an object")
    else {recipes: (.recipes | to_entries | map({key, value: {doc: .value.doc, parameters: .value.parameters, dependencies: .value.dependencies, private: (.value.private // false)}}) | from_entries), aliases: ((.aliases // {}) | to_entries | map({key, value: .value.target}) | from_entries)} end' "$1"
}
# Project separately: failures inside process substitutions are otherwise hidden
# by diff's exit status and can incorrectly report a match.
if ! project just-recipes.json >"$tmp/committed.json"; then
  echo "error: committed just-recipes.json is misshapen or vacuous — refusing to certify" >&2
  exit 1
fi
if ! project "$tmp/fresh.json" >"$tmp/projected.json"; then
  echo "error: fresh just --dump output is misshapen or vacuous — refusing to certify" >&2
  exit 1
fi
if ! diff "$tmp/committed.json" "$tmp/projected.json"; then
  echo "error: root just-recipes.json has drifted from the justfile — run 'just just-recipes' and commit the result" >&2
  exit 1
fi
echo "✓ root just-recipes.json matches the justfile"
