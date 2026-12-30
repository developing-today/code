#!/usr/bin/env bash
# Usage: id-payment-commits.test.sh (no arguments).
# Oracle: the exact push trigger, all qualifying revisions and the immutable tip.
set -euo pipefail
unset GH_TOKEN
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
check() {
  local out
  out=$(bash "$here/id-payment-commits.sh") || return 1
  sed -n 's/^matrix=//p' <<<"$out" >"$tmp/plan"
  grep '^revisions=' <<<"$out"
}
reject() { if "$@" >/dev/null 2>&1; then
  echo "Expected rejection"
  exit 1
fi; }
# #32970. The workflow owns path filtering. Generate an intermediate revision
# for each external integration, followed by an unrelated tip. No metadata
# is available for this fixture, so every revision must be retained.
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
# #32972. The oracle is the ordered SHA list from the push. Flatten
# exactly the slots the workflow runs, including partial final groups.
for n in 1 2 8 9 255 256 257 2048; do
  jq -nc --argjson n "$n" --arg tip "$GITHUB_SHA" '
    {size:$n, commits: ([range(1;$n)|{id:(("0"*40 + tostring)[-40:])}] + [{id:$tip}])}
  ' >"$GITHUB_EVENT_PATH"
  rows=$(check)
  want=$(jq -c '[.commits[].id]' "$GITHUB_EVENT_PATH")
  [[ $rows == "revisions=$want" ]]
  jq -e --argjson n "$n" --slurpfile source "$GITHUB_EVENT_PATH" '
    (.include|length) == ($n/8|ceil) and (.include|length) <= 256 and
    ([.include[].label]|unique|length) == (.include|length) and
    all(.include[]; length >= 2 and length <= 9) and
    [.include[] | . as $row | range(0;8) | $row["slot"+tostring] // empty] ==
      [$source[0].commits[].id]
  ' "$tmp/plan" >/dev/null
  echo "Payment inventory $n in $(jq '.include|length' "$tmp/plan") groups" >&2
done
cp "$GITHUB_EVENT_PATH" "$tmp/large"
for change in '.size=2049' '.commits[257].id="bad"' '.commits[-1].id=("b"*40)' \
  '.size=2049 | .commits += [.commits[0]]' 'del(.commits)'; do
  jq "$change" "$tmp/large" >"$GITHUB_EVENT_PATH"
  reject check
done
# Every slot must run independently of failed siblings. Job names and
# step names are also part of the assessment lookup contract.
for i in {0..7}; do
  grep -Fq "      - name: simulate (\${{ matrix.slot$i }})" "$workflow"
  grep -Fq "        if: \${{ !cancelled() && steps.runtime.outcome == 'success' && matrix.slot$i != '' }}" "$workflow"
  grep -Fq "          revision: \${{ matrix.slot$i }}" "$workflow"
done
[[ $(grep -Fc '        uses: ./.github/actions/id-payment-revision' "$workflow") == 8 ]]
# A path list in a push event is insufficient to exclude intermediate
# revisions. Test against the shape of GitHub's exact-commit response.
export GH_TOKEN=fixture GITHUB_REPOSITORY=example/code
export PATH="$tmp:$PATH"
cat >"$tmp/gh" <<'FAKE'
#!/usr/bin/env bash
set -eu
[[ $# == 2 && $1 == api && $2 =~ ^repos/example/code/commits/([a-f0-9]{40})\?per_page=100$ ]]
sha=${BASH_REMATCH[1]}
dir=$(dirname "$0")
echo "$sha" >> "$dir/calls"
cat "$dir/$sha.json"
FAKE
chmod +x "$tmp/gh"
other=8f321b9711d6820eace32c58248a8593e200c359
printf '{"commits":[{"id":"%s"},{"id":"%s","modified":["README.md"]}]}' "$other" "$GITHUB_SHA" >"$GITHUB_EVENT_PATH"
single="revisions=[\"$GITHUB_SHA\"]"
both="revisions=[\"$other\",\"$GITHUB_SHA\"]"
evidence() {
  jq -nc --arg sha "$other" --arg parent "$GITHUB_SHA" \
    "{sha:\$sha,parents:[{sha:\$parent}],files:[$1]}" >"$tmp/$other.json"
}
# The 52135260505 historical native shell change must not run modern tooling.
evidence '{filename:"pkgs/id/crates/id-native-shell/tests/native_shell_parity_1530z.rs",status:"added"}'
[[ $(check) == "$single" ]]
[[ $(cat "$tmp/calls") == "$other" ]]
for status in added modified removed; do
  evidence "{filename:\"pkgs/id-explorer/src/payments/contracts.mjs\",status:\"$status\"}"
  [[ $(check) == "$both" ]]
done
for item in \
  '{filename:"README.md",previous_filename:"pkgs/id-explorer/src/named-release.mjs",status:"renamed"}' \
  '{filename:"pkgs/id-explorer/player/isolation/purchase-view.mjs",previous_filename:"README.md",status:"renamed"}' \
  '{filename:"README.md",status:"renamed"}' \
  '{filename:"README.md",status:"other"}' \
  '{filename:".github/actions/id-payment-revision/action.yml",status:"modified"}' \
  '{filename:".github/scripts/id-payment-scope.py",status:"modified"}' \
  '{filename:"pkgs/id-explorer/test/payment-fuzz/a.mjs",status:"modified"}' \
  '{filename:"pkgs/id-explorer/test/payments-abc.mjs",status:"modified"}'; do
  evidence "$item"
  [[ $(check) == "$both" ]]
done
evidence 'range(99) | {filename:("docs/" + tostring),status:"modified"}'
[[ $(check) == "$single" ]]
for change in '.files += [.files[0]]' '.parents += [.parents[0]]' '.sha="bad"' '.files=null' '.files=[]'; do
  jq "$change" "$tmp/$other.json" >"$tmp/new"
  cp "$tmp/$other.json" "$tmp/saved"
  mv "$tmp/new" "$tmp/$other.json"
  [[ $(check) == "$both" ]]
  mv "$tmp/saved" "$tmp/$other.json"
done
echo invalid >"$tmp/$other.json"
[[ $(check) == "$both" ]]
rm "$tmp/$other.json"
[[ $(check) == "$both" ]]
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
