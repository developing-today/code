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
# (#23824 committed side, #23893 fresh side). The projected fields'
# types are validated too (#23923): the jq projection copies doc /
# parameters / dependencies / private / alias target verbatim, so
# equal wrong-typed garbage on both sides would otherwise project
# equal and certify.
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
