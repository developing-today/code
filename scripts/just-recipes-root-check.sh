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
# not hang in the jq projection (#23804); a symlink could certify
# another tree's file (#24072, the pkgs/id twin's #23824 rule).
if [[ ! -f just-recipes.json || -L just-recipes.json ]]; then
  echo "error: just-recipes.json is not a regular file — refusing to certify" >&2
  exit 1
fi
# Duplicate JSON keys silently last-win in jq, and the projection
# copies doc / parameters / dependencies / private / alias target
# verbatim, so equal wrong-typed garbage on both sides would project
# equal and certify (#24018, the root twin of the pkgs/id #23923
# typed validation). Validate types on both sides before projecting.
validate_json() { # file, label
  python3 -I -c '
import json, sys
def hook(pairs):
    keys = [k for k, _ in pairs]
    if len(keys) != len(set(keys)):
        raise ValueError("duplicate key")
    return dict(pairs)
def check(doc):
    if not isinstance(doc, dict):
        raise ValueError("top level is not an object")
    recipes = doc.get("recipes")
    if not isinstance(recipes, dict):
        raise ValueError("recipes is not an object")
    for name, recipe in recipes.items():
        if not isinstance(recipe, dict):
            raise ValueError(f"recipe {name!r} is not an object")
        if not isinstance(recipe.get("doc"), (str, type(None))) or "doc" not in recipe:
            raise ValueError(f"recipe {name!r} doc is not a string or null")
        params = recipe.get("parameters")
        if not isinstance(params, list) or not all(isinstance(p, dict) for p in params):
            raise ValueError(f"recipe {name!r} parameters is not a list of objects")
        deps = recipe.get("dependencies")
        if not isinstance(deps, list) or not all(
            isinstance(d, dict) and isinstance(d.get("recipe"), str) for d in deps
        ):
            raise ValueError(f"recipe {name!r} dependencies is not a list of objects with a string recipe")
        if "private" in recipe and not isinstance(recipe["private"], bool):
            raise ValueError(f"recipe {name!r} private is not a boolean")
    aliases = doc.get("aliases", {})
    if not isinstance(aliases, dict):
        raise ValueError("aliases is not an object")
    for name, alias in aliases.items():
        if not isinstance(alias, dict) or not isinstance(alias.get("target"), str):
            raise ValueError(f"alias {name!r} target is not a string")
try:
    with open(sys.argv[1]) as fh:
        check(json.load(fh, object_pairs_hook=hook))
except Exception as exc:
    print(f"error: {sys.argv[2]}: {exc}", file=sys.stderr)
    sys.exit(1)
' "$1" "$2"
}
if ! validate_json just-recipes.json just-recipes.json; then
  exit 1
fi
# || tmp="" keeps the guard reachable under set -e when mktemp fails.
tmp="$(mktemp -d)" || tmp=""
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
