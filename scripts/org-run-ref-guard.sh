#!/usr/bin/env bash
# org-run ref guard (developing-today/code#23288).
#
# stdin: the resolved org-run matrix (JSON array of legs, the same shape
# the setup job in .github/workflows/org-run.yml builds): single legs
# carry .repo/.ref, together legs carry .checkouts[] with .repo/.ref.
# stdout: comma-separated "repo@ref" pairs for refs that look like an
# abbreviated commit SHA (7-39 hex chars) yet name neither a branch nor
# a tag in their repo; empty when every hex-looking ref resolves.
# A 40-char full SHA, a non-hex ref, and an empty ref pass without a
# lookup. A failed `git ls-remote` exits 2 with the reason on stderr,
# so a network/access failure is never misreported as an abbreviated SHA.
#
# A misshapen matrix is likewise exit 2 with the reason on stderr
# (#23697): empty or non-JSON stdin, a non-array or empty top level, a
# leg whose mode is neither "single" nor "together", a missing/empty/
# non-string repo or ref, or an empty/misshapen checkouts list must
# never be certified as "no bad refs", and no ls-remote may run for a
# matrix that failed validation. Duplicate JSON keys at any level and
# whitespace/control characters in a repo or ref are likewise
# misshapen (#23873): duplicate keys used to collapse last-wins in jq
# before validation (an abbreviated-SHA ref overwritten by "main"
# passed silently), and a newline-bearing repo split the tab-separated
# intermediate so ls-remote ran against a repo named after the ref.
# The guard takes no arguments.
set -euo pipefail

# Caller-set git redirection variables would make the ls-remote below
# run in the caller's repository context (its config, e.g.
# url.insteadOf rewrites, applying to the lookup) instead of resolving
# against github.com/${repo} (#24161, the #23879 pattern).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

if [ "$#" -ne 0 ]; then
  echo "usage: org-run-ref-guard.sh < matrix.json" >&2
  # %q-quote each argument (#24206): a newline-bearing argument must
  # not forge log/workflow-command lines, the #23873 rule applied to
  # the command line as well as the matrix.
  printf 'org-run-ref-guard: unexpected argument(s):' >&2
  for arg in "$@"; do printf ' %q' "$arg" >&2; done
  printf '\n' >&2
  exit 2
fi

# Validate stdin and emit either one "ERROR<tab>reason" line or the
# tab-separated repo/ref pairs to resolve. Validating repo as
# owner/name and rejecting whitespace/control in repo/ref also keeps
# tab/newline-bearing values out of the tab-separated intermediate,
# where an empty repo field used to collapse and shift the ref into
# the repo slot. Python (not jq) parses the matrix so duplicate keys
# are visible instead of collapsing last-wins (#23873).
if ! validated=$(python3 /dev/fd/3 3<<'PYEOF'
import json
import re
import sys


class DuplicateKey(Exception):
    pass


def no_duplicate_keys(pairs):
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise DuplicateKey(key)
        obj[key] = value
    return obj


def reject_constant(name):
    raise ValueError(f"invalid JSON constant {name}")


try:
    raw = sys.stdin.buffer.read().decode("utf-8")
    matrix = json.loads(
        raw,
        object_pairs_hook=no_duplicate_keys,
        parse_constant=reject_constant,
    )
except DuplicateKey as exc:
    print(f"ERROR\tduplicate key {exc.args[0]!r} in matrix JSON")
    sys.exit(0)
except (ValueError, RecursionError):
    sys.exit(1)

REPO_RE = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+")
HEX_RE = re.compile(r"[0-9a-fA-F]{7,39}")


def repo_ok(value):
    return (
        isinstance(value, str)
        and REPO_RE.fullmatch(value) is not None
        and all(part not in (".", "..") for part in value.split("/"))
    )


def ref_ok(value):
    # Empty ref is allowed (default branch); whitespace/control can
    # never appear in a git ref and would forge output lines or split
    # the tab-separated intermediate (#23873).
    return isinstance(value, str) and all(
        ord(ch) > 32 and ord(ch) != 127 for ch in value
    )


def checkout_error(checkout):
    if not isinstance(checkout, dict):
        return "each checkout must be an object"
    if not repo_ok(checkout.get("repo")):
        return "checkout repo must be an owner/name string"
    if not ref_ok(checkout.get("ref")):
        return "checkout ref must be a string without whitespace/control"
    return None


def leg_error(leg):
    if not isinstance(leg, dict):
        return "each leg must be an object"
    if leg.get("mode") == "single":
        if not repo_ok(leg.get("repo")):
            return "single leg repo must be an owner/name string"
        if not ref_ok(leg.get("ref")):
            return "single leg ref must be a string without whitespace/control"
        return None
    if leg.get("mode") == "together":
        checkouts = leg.get("checkouts")
        if not isinstance(checkouts, list) or not checkouts:
            return "together leg checkouts must be a non-empty array"
        for checkout in checkouts:
            error = checkout_error(checkout)
            if error:
                return error
        return None
    return 'leg mode must be "single" or "together"'


if not isinstance(matrix, list):
    print("ERROR\tmatrix must be a JSON array of legs")
elif not matrix:
    print("ERROR\tmatrix must contain at least one leg")
else:
    error = next((e for e in map(leg_error, matrix) if e), None)
    if error:
        print(f"ERROR\t{error}")
    else:
        pairs = set()
        for leg in matrix:
            checkouts = leg["checkouts"] if leg["mode"] == "together" else [leg]
            for checkout in checkouts:
                if HEX_RE.fullmatch(checkout["ref"]):
                    pairs.add((checkout["repo"], checkout["ref"]))
        for repo, ref in sorted(pairs):
            print(f"{repo}\t{ref}")
PYEOF
); then
  echo "org-run-ref-guard: stdin is not valid JSON" >&2
  exit 2
fi

case "$validated" in
  ERROR$'\t'*)
    echo "org-run-ref-guard: invalid matrix: ${validated#ERROR$'\t'}" >&2
    exit 2
    ;;
esac
hex_refs="$validated"

bad=()
while IFS=$'\t' read -r repo ref; do
  [ -n "$repo" ] || continue
  if ! out=$(git ls-remote "https://github.com/${repo}.git" "refs/heads/${ref}" "refs/tags/${ref}"); then
    echo "org-run-ref-guard: git ls-remote failed for ${repo} (network or repo access)" >&2
    exit 2
  fi
  if [ -n "$out" ]; then
    continue
  fi
  bad+=("${repo}@${ref}")
done <<<"$hex_refs"

bad_refs=""
for pair in "${bad[@]}"; do
  if [ -z "$bad_refs" ]; then
    bad_refs="$pair"
  else
    bad_refs="$bad_refs, $pair"
  fi
done
echo "$bad_refs"
