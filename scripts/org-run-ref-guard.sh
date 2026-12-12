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
# matrix that failed validation. The guard takes no arguments.
set -euo pipefail

if [ "$#" -ne 0 ]; then
  echo "usage: org-run-ref-guard.sh < matrix.json" >&2
  echo "org-run-ref-guard: unexpected argument(s): $*" >&2
  exit 2
fi

# Slurp stdin so empty input and multiple JSON values are visible, and
# emit either one "ERROR<tab>reason" line or the tab-separated
# repo/ref pairs to resolve. Validating repo as owner/name also keeps
# tab/newline-bearing values out of the tab-separated intermediate,
# where an empty repo field used to collapse and shift the ref into
# the repo slot.
if ! validated=$(jq -sr '
  def repo_ok: type == "string"
    and test("^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
    and (split("/") | all(. != "." and . != ".."));
  def checkout_error:
    if type != "object" then "each checkout must be an object"
    elif (.repo | repo_ok | not) then "checkout repo must be an owner/name string"
    elif (.ref | type != "string") then "checkout ref must be a string"
    else empty end;
  def leg_error:
    if type != "object" then "each leg must be an object"
    elif .mode == "single" then
      if (.repo | repo_ok | not) then "single leg repo must be an owner/name string"
      elif (.ref | type != "string") then "single leg ref must be a string"
      else empty end
    elif .mode == "together" then
      if (.checkouts | type != "array" or length == 0)
      then "together leg checkouts must be a non-empty array"
      else (.checkouts[] | checkout_error) end
    else "leg mode must be \"single\" or \"together\"" end;
  if length != 1 then "ERROR\tstdin must contain exactly one JSON matrix"
  elif (.[0] | type != "array") then "ERROR\tmatrix must be a JSON array of legs"
  elif (.[0] | length == 0) then "ERROR\tmatrix must contain at least one leg"
  else
    (.[0] | ([.[] | leg_error] | first) as $err
     | if $err then "ERROR\t\($err)"
       else
         [ .[] |
           if .mode == "together" then
             .checkouts[] | select(.ref | test("^[0-9a-fA-F]{7,39}$")) | "\(.repo)\t\(.ref)"
           else
             select(.ref | test("^[0-9a-fA-F]{7,39}$")) | "\(.repo)\t\(.ref)"
           end
         ] | unique | join("\n")
       end)
  end' 2>/dev/null); then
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
