#!/usr/bin/env bash
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
here=$(cd "$(dirname "$0")" && pwd)
export RUNNER_TEMP="$tmp" GITHUB_STEP_SUMMARY="$tmp/summary" GITHUB_ACTOR=operator
export GITHUB_REPOSITORY=developing-today/code GITHUB_REF=refs/heads/main GITHUB_EVENT_NAME=workflow_dispatch
export SHA=0123456789abcdef0123456789abcdef01234567
export OCCURRENCE="123/2/$SHA/ledger/corpus" CLASSIFICATION=worker-noise EVIDENCE="Measured high wall/CPU ratio"
cat >"$tmp/gh" <<'MOCK'
#!/usr/bin/env bash
set -eu
case "$*" in
  'api repos/developing-today/code/actions/runs/123/attempts/2')
    echo '{"path":".github/workflows/id-payment-fuzz.yml","conclusion":"failure"}' ;;
  'api --paginate repos/developing-today/code/actions/runs/123/attempts/2/jobs?per_page=100')
    if [[ ${GROUP:-} == true ]]; then
      # A failed neighbour on page one, the requested SHA on page two.
      printf '{"jobs":[{"name":"simulate group 1","conclusion":"failure","id":41,"steps":[{"name":"simulate (%040d)","conclusion":"failure"}]}]}\n' 1
      printf '{"jobs":[{"name":"simulate group 2","conclusion":"failure","id":43,"steps":[{"name":"simulate (%s)","conclusion":"%s"}]}]}\n' "$SHA" "${RESULT:-failure}"
      exit 0
    fi
    printf '{"jobs":[{"name":"simulate (%s)","conclusion":"%s","id":42}]}\n' "$SHA" "${RESULT:-failure}" ;;
  'issue comment 32587 --body-file '*)
    cp "$5" "$RUNNER_TEMP/comment" ;;
  *) exit 1 ;;
esac
MOCK
chmod +x "$tmp/gh"
export PATH="$tmp:$PATH"
check() { bash "$here/id-payment-assess.sh"; }
reject() { if check >/dev/null 2>&1; then
  echo "Assessment should have failed"
  exit 1
fi; }
CLASSIFICATION=unclassified reject
RESULT=success reject
GITHUB_REF=refs/heads/dev reject
EVIDENCE="" reject
OCCURRENCE="123/2/main/model/corpus" reject
[[ ! -f $tmp/comment ]]
check
cmp "$tmp/comment" "$GITHUB_STEP_SUMMARY"
grep -q 'runs/123/job/42' "$tmp/comment"
grep -qF "$EVIDENCE" "$tmp/comment"
export GROUP=true
RESULT=success reject
RESULT=skipped reject
OCCURRENCE="123/2/$SHA/runner/missing" RESULT=skipped check
grep -q 'runs/123/job/43' "$RUNNER_TEMP/comment"
RESULT=timed_out check
grep -q 'runs/123/job/43' "$RUNNER_TEMP/comment"
check
grep -q 'runs/123/job/43' "$RUNNER_TEMP/comment"
echo 'Payment assessment checks passed'
