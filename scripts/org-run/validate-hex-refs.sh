#!/usr/bin/env bash
# Validate org-run's 7–39-character hex refs before checkout.
# Invocation: MATRIX_JSON=<expanded matrix JSON> CLONE_TOKEN=<optional repo token> $0
set -euo pipefail

if [ "$#" -ne 0 ]; then
  echo "usage: MATRIX_JSON=<json> CLONE_TOKEN=<token> $0" >&2
  exit 2
fi
if [ -z "${MATRIX_JSON:-}" ]; then
  echo "MATRIX_JSON is required" >&2
  exit 2
fi
if ! jq -e 'type == "array"' >/dev/null <<<"$MATRIX_JSON"; then
  echo "MATRIX_JSON must be an array" >&2
  exit 2
fi

clone_token=${CLONE_TOKEN:-}
if [ -n "$clone_token" ]; then
  echo "::add-mask::$clone_token"
fi

bad_refs=()
while IFS=$'\t' read -r repo ref; do
  [ -n "$repo" ] || continue
  case "$repo" in
    developing-today/code|developing-today-forks/opencode|developing-today-forks/openchamber)
      if [ -z "$clone_token" ]; then
        echo "::error::cannot resolve hex ref $repo@$ref: REPO_AUTOMATION_TOKEN is unavailable"
        exit 1
      fi
      url="https://x-access-token:${clone_token}@github.com/${repo}.git"
      ;;
    *)
      url="https://github.com/${repo}.git"
      ;;
  esac

  remote_refs=$(git ls-remote --heads --tags "$url" "refs/heads/$ref" "refs/tags/$ref") || {
    echo "::error::could not resolve branch or tag $repo@$ref"
    exit 1
  }
  [ -n "$remote_refs" ] || bad_refs+=("$repo@$ref")
done < <(jq -r '
  [ .[] |
    if .mode == "together" then .checkouts[] else . end
    | select(.ref | test("^[0-9a-fA-F]{7,39}$"))
    | [.repo, .ref] | join("\t")
  ] | .[]' <<<"$MATRIX_JSON")

if [ "${#bad_refs[@]}" -gt 0 ]; then
  joined=$(IFS=', '; echo "${bad_refs[*]}")
  echo "::error::ref looks like an abbreviated commit SHA: $joined — pass the full 40-character SHA, or an existing branch or tag name"
  exit 1
fi
