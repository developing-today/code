#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GITHUB_EVENT_PATH="$tmp/event" GITHUB_EVENT_NAME=push GITHUB_REF=refs/heads/main
export GITHUB_SHA=dddddddddddddddddddddddddddddddddddddddd
other=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
check() { bash "$here/id-payment-commits.sh"; }
reject() { if "$@" >/dev/null 2>&1; then echo "Expected rejection"; exit 1; fi; }
printf '{"commits":[{"id":"%s"},{"id":"%s"},{"id":"%s"}]}' "$other" "$GITHUB_SHA" "$other" >"$GITHUB_EVENT_PATH"
[[ $(check) == "revisions=[\"$other\",\"$GITHUB_SHA\"]" ]]
echo '{"commits":[{"id":"HEAD"}]}' >"$GITHUB_EVENT_PATH"
reject check
export GITHUB_EVENT_NAME=workflow_dispatch PAYMENT_FUZZ_SIGNIFICANT_WIP="$other"
[[ $(check) == "revisions=[\"$other\"]" ]]
export GITHUB_REF=refs/heads/dev
reject check
export GITHUB_REF=refs/heads/main FAILURE="$(printf '%064d' 123)" FIX_PR=123
reject check
unset PAYMENT_FUZZ_SIGNIFICANT_WIP
[[ $(check) == "revisions=[\"$GITHUB_SHA\"]" ]]
export FIX_PR='-1'
reject check
echo 'Payment revision selection passed'
