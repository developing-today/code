#!/usr/bin/env bash
# Usage: id-payment-commits.test.sh (no arguments).
# Oracle: the exact push trigger, all qualifying revisions and the immutable tip.
set -euo pipefail
if (($#)); then
  printf 'Unexpected argument: %q\n' "$1" >&2
  exit 2
fi
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GITHUB_EVENT_PATH="$tmp/event" GITHUB_EVENT_NAME=push GITHUB_REF=refs/heads/main
export GITHUB_SHA=dddddddddddddddddddddddddddddddddddddddd
other=ffffffffffffffffffffffffffffffffffffffff
check() { bash "$here/id-payment-commits.sh"; }
reject() { if "$@" >/dev/null 2>&1; then
  echo "Expected rejection"
  exit 1
fi; }
# #32970. The workflow owns path filtering. Generate an intermediate revision
# for each external integration, followed by an unrelated tip. An additional
# matrix-level filter would lose coverage when a push omits per-SHA paths.
workflow="$here/../workflows/id-payment-fuzz.yml"
paths=$(sed -n '/^  push:/,/^  workflow_dispatch:/s/^      - "\(pkgs\/id-explorer\/[^*]*\)"$/\1/p' "$workflow")
for module in player/isolation/{condition-wallet,payment-consent,purchase-view,storage-view}.mjs \
  src/{named-release,storage-allowances,storage-host,storage-usage}.mjs src/realms-release.ts; do
  grep -Fxq "pkgs/id-explorer/$module" <<<"$paths" || {
    echo "Missing payment trigger for $module"
    exit 1
  }
done
# Negative oracle. No unrelated-only push should start a simulation. The
# Bash matcher is conservative here: even a single star may span a slash.
while IFS= read -r pattern; do
  for unrelated in README.md pkgs/id-explorer/{src/catalog,player/isolation/sandbox,test/catalog.test}.mjs; do
    if [[ $unrelated == $pattern ]]; then
      echo "Unrelated path $unrelated matches payment trigger $pattern"
      exit 1
    fi
  done
done < <(sed -n '/^  push:/,/^  workflow_dispatch:/s/^      - "\(.*\)"$/\1/p' "$workflow")
jq -Rn --arg tip "$GITHUB_SHA" '
  [inputs] | to_entries | { commits: ([.[] | {
    id: ("0000000000000000000000000000000000000000" + (.key+1|tostring))[-40:],
    modified: [.value]
  }] + [{id:$tip, modified:["README.md"]}]) }
' <<<"$paths" >"$GITHUB_EVENT_PATH"
expected=$(jq -c '[.commits[].id]' "$GITHUB_EVENT_PATH")
[[ $(check) == "revisions=$expected" ]]
# Push payloads without file lists and duplicate IDs must still work.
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
