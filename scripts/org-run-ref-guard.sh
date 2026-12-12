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
set -euo pipefail

hex_refs=$(jq -r '
  [ .[] |
    if .mode == "together" then
      .checkouts[] | select(.ref | test("^[0-9a-fA-F]{7,39}$")) | "\(.repo)\t\(.ref)"
    else
      select(.ref | test("^[0-9a-fA-F]{7,39}$")) | "\(.repo)\t\(.ref)"
    end
  ] | unique | join("\n")')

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
