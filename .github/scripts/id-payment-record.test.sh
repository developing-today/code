#!/usr/bin/env bash
# #32587. Fleet only. Exercise the actual trusted recorder and publisher
# with inert git / gh stand-ins. No repository writes or network operations.
set -euo pipefail
cd "$(dirname "$0")/../.."
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
export temp
export dir=pkgs/id-explorer/test/payment-fuzz
export GITHUB_RUN_ID=123 GITHUB_RUN_ATTEMPT=2 GITHUB_REPOSITORY=developing-today/code
export GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF=refs/heads/main
export GITHUB_SHA=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
other=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
export FIXED=false FIX_PR=17 PR_STATE=OPEN PAYMENT_FUZZ_SIGNIFICANT_WIP=''
unset GH_TOKEN GITHUB_TOKEN
mkdir -p "$temp/bin"
cat >"$temp/bin/git" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
case "$1" in
  worktree)
    [[ $2 == add && $3 == -b && $5 == "$RUNNER_TEMP/corpus-pr" ]]
    mkdir -p "$5/$dir"
    cp "$dir"/*.mjs "$5/$dir/"
    cp "$temp/original" "$5/$dir/corpus.jsonl" ;;
  rev-parse) echo "${MOCK_HEAD:-$GITHUB_SHA}" ;;
  diff) cmp -s "$temp/original" "$dir/corpus.jsonl" ;;
  add|-c) [[ ${!#} == "$dir/corpus.jsonl" ]] ;;
  push) [[ $2 == origin && $3 == "HEAD:refs/heads/graph/32587-corpus-123-2" ]] ;;
  *) exit 17 ;;
esac
STUB
cat >"$temp/bin/gh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
case "$1 $2" in
  'issue comment')
    [[ $3 == 32587 && $4 == --body ]]
    printf '%s\n' "$5" >> "$RUNNER_TEMP/issue" ;;
  'pr view')
    [[ $3 == 17 ]]
    printf '{"state":"%s","number":17,"baseRefName":"main"}\n' "$PR_STATE" ;;
  'pr create')
    [[ $3 == --base && $4 == main ]]
    printf '%s\n' "$*" >> "$RUNNER_TEMP/pr" ;;
  *) exit 17 ;;
esac
STUB
chmod +x "$temp/bin/git" "$temp/bin/gh"
export PATH="$temp/bin:$PATH"
[[ $(command -v git) == "$temp/bin/git" && $(command -v gh) == "$temp/bin/gh" ]]

# A previously filed failure still repros. Preserve its observation and
# earlier link when attaching the new, still-open claim.
node --input-type=module <<'JS'
import { writeFileSync } from "node:fs";
import { generate } from "./pkgs/id-explorer/test/payment-fuzz/generate.mjs";
import { failureId, readCorpus } from "./pkgs/id-explorer/test/payment-fuzz/promote.mjs";
const previous = { ...generate(0), backend: "model", observed: { missing: true }, commit: "c".repeat(40),
  status: "unresolved", fixes: [10] };
const rows = [...readCorpus().filter(x => x.status === "fixture"), { ...previous, id: failureId(previous) }];
writeFileSync(process.env.temp + "/original", rows.map(x => JSON.stringify(x) + "\n").join(""));
JS
id=$(tail -1 "$temp/original" | jq -r .id)
export FAILURE="$id"
start() {
  RUNNER_TEMP=$(mktemp -d "$temp/test.XXXXXX")
  export RUNNER_TEMP
  export SIMULATION="$1" REVISIONS="[\"$GITHUB_SHA\"]"
  corpus="$RUNNER_TEMP/corpus-pr/$dir/corpus.jsonl"
}
artifact() {
  local path="$RUNNER_TEMP/results/payment-$1-2"
  mkdir -p "$path"
  DEST="$path" SHA="$1" CASE="$2" node --input-type=module <<'JS'
import { writeFileSync } from "node:fs";
import { generate } from "./pkgs/id-explorer/test/payment-fuzz/generate.mjs";
import { generateIntegrated } from "./pkgs/id-explorer/test/payment-fuzz/integrated-cases.mjs";
import { run, saveReport, backends } from "./pkgs/id-explorer/test/payment-fuzz/run.mjs";
const { CASE: test, SHA: commit, DEST: dest } = process.env;
for (const backend of backends) {
  if (backend === "ledger" && test === "absent") continue;
  const fail = backend === "model" && test !== "budget";
  let clock = 0;
  const seed = ["new", "bad", "wrong"].includes(test) ? 1 : 0;
  const saved = (backend === "integrated" ? generateIntegrated : generate)(seed);
  const trial = run({ backend, seed, corpus: [], count: test === "systemic" && fail ? 20 : 1,
    execute: () => fail ? undefined : saved.expected,
    now: () => test === "budget" && backend === "model" ? (clock += 5000) : 0 });
  if (test === "wrong" && fail) trial.report.assessment.occurrences[0].metric = "::error::injected";
  if (test === "lost" && fail) trial.report.candidateCount = 2;
  saveReport(trial.report, { ...process.env, RUNNER_TEMP: dest, PAYMENT_FUZZ_COMMIT: commit,
    GITHUB_RUN_ATTEMPT: test === "old" && fail ? "1" : "2" });
  if (fail && trial.candidates.length) {
    const row = { ...trial.candidates[0], commit };
    if (test === "bad") row.input.extra = "sensitive-unknown";
    writeFileSync(dest + "/payment-failures-" + process.pid + "-model.jsonl", JSON.stringify(row) + "\n");
  }
}
JS
}
record() { bash .github/scripts/id-payment-record.sh; }
reject() { if record; then
  echo "Expected rejection"
  exit 1
fi; }
start failure
artifact "$GITHUB_SHA" replay
record
grep -q "123/2/$GITHUB_SHA/model/correctness 1 cases" "$RUNNER_TEMP/issue"
grep -q "Link $id to #17" "$RUNNER_TEMP/pr"
tail -1 "$corpus" | jq -e '.status=="unresolved" and .fixes==[10,17] and .observed.missing' >/dev/null

export FIXED=true
start failure
artifact "$GITHUB_SHA" replay
reject
[[ ! -f $RUNNER_TEMP/pr ]]
start success
reject # still open
export PR_STATE=MERGED
start success
export MOCK_HEAD="$other"
reject # moved head
unset MOCK_HEAD
start success
record
tail -1 "$corpus" | jq -e '.status=="fixed" and .fixes==[10,17]' >/dev/null

export FAILURE='' FIX_PR='' FIXED=false
start failure
artifact "$GITHUB_SHA" new
record # ordinary main dispatch must retain new failures
tail -1 "$corpus" | jq -e --arg sha "$GITHUB_SHA" '.commit==$sha and .status=="unresolved"' >/dev/null

export GITHUB_EVENT_NAME=push
for fault in absent wrong old bad lost; do
  start failure
  export REVISIONS="[\"$GITHUB_SHA\",\"$other\"]"
  artifact "$GITHUB_SHA" "$fault"
  artifact "$other" new
  reject
  grep -q "$GITHUB_SHA" "$RUNNER_TEMP/issue"
  grep -q "123/2/$other/model/correctness" "$RUNNER_TEMP/issue"
  if grep -qE 'injected|sensitive-unknown' "$RUNNER_TEMP/issue"; then exit 1; fi
  tail -1 "$corpus" | jq -e --arg sha "$other" '.commit==$sha' >/dev/null
  [[ -s $RUNNER_TEMP/pr ]]
done
start failure
artifact "$GITHUB_SHA" budget
record
for metric in corpus generated all-atomic; do
  grep -q "123/2/$GITHUB_SHA/model/$metric " "$RUNNER_TEMP/issue"
done
[[ ! -f $RUNNER_TEMP/pr ]]
start failure
artifact "$GITHUB_SHA" systemic
record
grep -q 'systemic failure' "$RUNNER_TEMP/issue"
[[ ! -f $RUNNER_TEMP/pr ]]
echo "Payment recording checks passed"
