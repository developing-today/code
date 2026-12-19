#!/usr/bin/env bash
# Unit & contract tests for .github/scripts/delivery-worker-release.sh (#28193, #3352).
# Zero network calls: uses temporary bare/worktree git repos and stub binaries.
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$DIR/../.." && pwd)"
SCRIPT="$DIR/delivery-worker-release.sh"
UNITS_JSON="$REPO_ROOT/deploy/units.json"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

# Build a temporary git repository with origin/main and commits C1 -> C2, plus side branch S1.
make_git_repo() {
  local base="$TMP/git"
  mkdir -p "$base/origin.git" "$base/work"
  git init --bare -b main "$base/origin.git" >/dev/null
  git init -b main "$base/work" >/dev/null
  git -C "$base/work" config user.email "test@example.invalid"
  git -C "$base/work" config user.name "Test"
  git -C "$base/work" remote add origin "$base/origin.git"

  echo "one" >"$base/work/file.txt"
  git -C "$base/work" add file.txt
  git -C "$base/work" commit -m "c1" >/dev/null
  C1="$(git -C "$base/work" rev-parse HEAD)"

  echo "two" >"$base/work/file.txt"
  git -C "$base/work" add file.txt
  git -C "$base/work" commit -m "c2" >/dev/null
  C2="$(git -C "$base/work" rev-parse HEAD)"
  git -C "$base/work" push -u origin main >/dev/null 2>&1

  git -C "$base/work" checkout -qb feat/side "$C1"
  echo "side" >"$base/work/file.txt"
  git -C "$base/work" add file.txt
  git -C "$base/work" commit -m "side" >/dev/null
  S1="$(git -C "$base/work" rev-parse HEAD)"
  git -C "$base/work" checkout -q main
  git -C "$base/work" fetch -q origin
  WORK_REPO="$base/work"
}

make_git_repo
DIGEST="sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"

# Recording stub binaries.
CALL_LOG="$TMP/calls.log"
FLEET_ARGS_LOG="$TMP/fleet-args.log"
MOCK_CURL_BODY="$TMP/curl-body.json"

cat >"$TMP/stub-deploy" <<EOF
#!/usr/bin/env bash
set -euo pipefail
echo "deploy \$*" >>"$CALL_LOG"
if [[ \${MOCK_DEPLOY_FAIL:-0} == 1 ]]; then
  echo "simulated deploy failure" >&2
  exit 1
fi
out=""
while ((\$#)); do
  if [[ \$1 == --github-output ]]; then out="\$2"; shift 2; else shift; fi
done
if [[ -n \$out ]]; then
  echo "version_id=22222222-2222-4222-8222-222222222222" >>"\$out"
fi
if [[ -n \${MOCK_DEPLOY_SET_BODY:-} ]]; then
  printf '%s' "\$MOCK_DEPLOY_SET_BODY" >"$MOCK_CURL_BODY"
fi
EOF
chmod +x "$TMP/stub-deploy"

cat >"$TMP/stub-curl" <<EOF
#!/usr/bin/env bash
set -euo pipefail
echo "curl \$*" >>"$CALL_LOG"
if [[ \${MOCK_CURL_FAIL:-0} == 1 ]]; then
  exit 22
fi
cat "$MOCK_CURL_BODY"
EOF
chmod +x "$TMP/stub-curl"

cat >"$TMP/stub-fleet" <<EOF
#!/usr/bin/env bash
set -euo pipefail
echo "fleet \$*" >>"$CALL_LOG"
printf '%s\n' "\$*" >"$FLEET_ARGS_LOG"
if [[ \$1 == release && \$2 == attempt ]]; then
  echo '{"ok":true,"ledger_tip":"deadbeef"}'
  exit 0
fi
sha=""
noop="\${MOCK_FLEET_NOOP:-false}"
while ((\$#)); do
  if [[ \$1 == --sha ]]; then sha="\$2"; shift 2; else shift; fi
done
cat <<JSON
{
  "schema": "fleet-release-result/v1",
  "noop": \${noop},
  "dry_run": false,
  "kind": "unit-release",
  "sha": "\${sha}",
  "deploy_id": "0123456789abcdef",
  "seq": 1,
  "repo_tag": null,
  "unit_tags": {"fleet-hosted": "fleet-hosted/v0.1.0"},
  "prerelease_tags": {},
  "skipped_unchanged": [],
  "already_released": {},
  "release_urls": {},
  "ledger_tip": "abc123",
  "attempts": 1,
  "tags_landed": true,
  "github_converged": true
}
JSON
EOF
chmod +x "$TMP/stub-fleet"

base_args=(
  --unit fleet-hosted
  --sha "$C2"
  --artifact-digest "$DIGEST"
  --units-json "$UNITS_JSON"
  --repo-dir "$WORK_REPO"
  --deploy-cmd "$TMP/stub-deploy"
  --curl-bin "$TMP/stub-curl"
  --fleet-bin "$TMP/stub-fleet"
  --verify-attempts 2
  --verify-delay-seconds 0
  --now "2026-12-19T15:00:00Z"
)

expect_exit() {
  local expected="$1" desc="$2"
  shift 2
  local rc=0
  "$@" >"$TMP/last.out" 2>"$TMP/last.err" || rc=$?
  if [[ $rc -ne $expected ]]; then
    echo "STDOUT:"
    cat "$TMP/last.out" >&2
    echo "STDERR:"
    cat "$TMP/last.err" >&2
    fail "$desc: expected exit $expected, got $rc"
  fi
}

# 1. Strict #3352 argument rejection (zero subprocess calls).
rm -f "$CALL_LOG"
expect_exit 2 "unknown flag" bash "$SCRIPT" "${base_args[@]}" --bogus
expect_exit 2 "--opt=value syntax" bash "$SCRIPT" --unit=fleet-hosted --sha "$C2" --artifact-digest "$DIGEST"
expect_exit 2 "duplicate flag" bash "$SCRIPT" "${base_args[@]}" --unit fleet-hosted
expect_exit 2 "empty value" bash "$SCRIPT" "${base_args[@]}" --actor ""
expect_exit 2 "missing value" bash "$SCRIPT" "${base_args[@]}" --batch
expect_exit 2 "stray positional" bash "$SCRIPT" "${base_args[@]}" stray
expect_exit 2 "bad sha" bash "$SCRIPT" --unit fleet-hosted --sha notasha --artifact-digest "$DIGEST" --units-json "$UNITS_JSON"
expect_exit 2 "bad digest" bash "$SCRIPT" --unit fleet-hosted --sha "$C2" --artifact-digest "md5:abc" --units-json "$UNITS_JSON"
expect_exit 2 "no-latest on prerelease" bash "$SCRIPT" "${base_args[@]}" --channel prerelease --no-latest
expect_exit 2 "unknown unit" bash "$SCRIPT" --unit does-not-exist --sha "$C2" --artifact-digest "$DIGEST" --units-json "$UNITS_JSON"
expect_exit 2 "http health url" bash "$SCRIPT" "${base_args[@]}" --health-url "http://example.invalid/version"
mkfifo "$TMP/fifo"
expect_exit 2 "FIFO result-out" bash "$SCRIPT" "${base_args[@]}" --result-out "$TMP/fifo"
[[ ! -e $CALL_LOG ]] || fail "stub invoked during usage errors"

# 2. Production guard refuses non-main ref.
rm -f "$CALL_LOG"
expect_exit 3 "non-main ref refused" bash "$SCRIPT" "${base_args[@]}" --ref feat/side --deployed-sha "$C1"
grep -q '"not-on-main"' "$TMP/last.out" || fail "expected not-on-main code"
[[ ! -e $CALL_LOG ]] || fail "stub invoked on non-main ref"

# 3. Production guard refuses commit not reachable from origin/main.
expect_exit 3 "unreachable commit refused" bash "$SCRIPT" \
  --unit fleet-hosted --sha "$S1" --artifact-digest "$DIGEST" \
  --units-json "$UNITS_JSON" --repo-dir "$WORK_REPO" \
  --deploy-cmd "$TMP/stub-deploy" --curl-bin "$TMP/stub-curl" --fleet-bin "$TMP/stub-fleet"
grep -q '"not-on-main"' "$TMP/last.out" || fail "expected not-on-main for side commit"
[[ ! -e $CALL_LOG ]] || fail "stub invoked on unreachable commit"

# 4. Ancestry guard refuses older SHA overwriting newer serving SHA.
expect_exit 3 "stale-sha refused" bash "$SCRIPT" \
  --unit fleet-hosted --sha "$C1" --deployed-sha "$C2" --artifact-digest "$DIGEST" \
  --units-json "$UNITS_JSON" --repo-dir "$WORK_REPO" \
  --deploy-cmd "$TMP/stub-deploy" --curl-bin "$TMP/stub-curl" --fleet-bin "$TMP/stub-fleet"
grep -q '"stale-sha"' "$TMP/last.out" || fail "expected stale-sha code"
[[ ! -e $CALL_LOG ]] || fail "deploy invoked on stale-sha"

# 5. Ancestry guard refuses diverged SHA overwriting serving SHA.
expect_exit 3 "diverged sha refused" bash "$SCRIPT" \
  --unit fleet-hosted --sha "$C2" --deployed-sha "$S1" --artifact-digest "$DIGEST" \
  --units-json "$UNITS_JSON" --repo-dir "$WORK_REPO" \
  --deploy-cmd "$TMP/stub-deploy" --curl-bin "$TMP/stub-curl" --fleet-bin "$TMP/stub-fleet"
grep -q '"stale-sha"' "$TMP/last.out" || fail "expected stale-sha on diverged commit"
[[ ! -e $CALL_LOG ]] || fail "deploy invoked on diverged sha"

# 6. --dry-run succeeds without invoking deploy or fleet.
rm -f "$CALL_LOG"
expect_exit 0 "dry-run" bash "$SCRIPT" "${base_args[@]}" --deployed-sha "$C1" --dry-run
grep -q '"status": "dry-run"' "$TMP/last.out" || fail "expected dry-run status"
grep -q 'fleet-hosted.developing-today.workers.dev/version' "$TMP/last.out" || fail "expected verify.url from deploy/units.json"
[[ ! -e $CALL_LOG ]] || fail "dry-run must not call deploy/curl/fleet"

# 7. Deploy failure records failed attempt and never calls fleet release.
rm -f "$CALL_LOG"
MOCK_DEPLOY_FAIL=1 expect_exit 1 "deploy failure" bash "$SCRIPT" "${base_args[@]}" --deployed-sha "$C1"
grep -q '"status": "deploy-failed"' "$TMP/last.out" || fail "expected deploy-failed status"
grep -q '"attempt_recorded": true' "$TMP/last.out" || fail "expected attempt_recorded true"
grep -q 'fleet release attempt' "$CALL_LOG" || fail "expected fleet release attempt call"
if grep -qE '^fleet (release|pre-release) --unit' "$CALL_LOG"; then
  fail "must never mint tag on deploy failure"
fi

# 8. Live verify mismatch AFTER deploy records failed attempt, emits guidance, never calls fleet release.
rm -f "$CALL_LOG"
printf '{"version":"%s"}' "$C1" >"$MOCK_CURL_BODY"
expect_exit 1 "verify failure" bash "$SCRIPT" "${base_args[@]}" --deployed-sha "$C1"
grep -q '"status": "verify-failed"' "$TMP/last.out" || fail "expected verify-failed status"
grep -q '"tag_minted": false' "$TMP/last.out" || fail "expected tag_minted false"
grep -q '"guidance":' "$TMP/last.out" || fail "expected rollback/fix-forward guidance"
grep -q 'fleet release attempt' "$CALL_LOG" || fail "expected fleet release attempt on verify failure"
if grep -qE '^fleet (release|pre-release) --unit' "$CALL_LOG"; then
  fail "must never mint clean tag when live_verify fails"
fi

# 9. Full happy path: deploy -> verify exact SHA -> build evidence with live_verify.ok=true -> fleet release.
rm -f "$CALL_LOG"
printf '{"version":"%s"}' "$C1" >"$MOCK_CURL_BODY"
MOCK_DEPLOY_SET_BODY="{\"version\":\"$C2\"}" expect_exit 0 "happy path" \
  bash "$SCRIPT" "${base_args[@]}" --evidence-out "$TMP/ev.json" --github-output "$TMP/gh.out"
grep -q '"status": "ok"' "$TMP/last.out" || fail "expected ok status"
grep -q '"noop": false' "$TMP/last.out" || fail "expected noop false"
python3 - "$TMP/ev.json" "$C2" "$DIGEST" <<'PY'
import json, sys
ev = json.load(open(sys.argv[1]))
assert ev["schema"] == "fleet-release-evidence/v1"
assert ev["unit"] == "fleet-hosted"
assert ev["sha"] == sys.argv[2]
assert ev["artifact_digest"] == sys.argv[3]
assert ev["destination"]["class"] == "cloudflare-worker"
assert ev["live_verify"]["ok"] is True
assert ev["live_verify"]["observed"] == sys.argv[2]
assert ev["live_verify"]["expect"] == "source_sha"
PY
grep -q '^deployed_commit='"$C2"'$' "$TMP/gh.out" || fail "missing deployed_commit in github-output"
# Verify sequencing: deploy happened BEFORE fleet release!
deploy_ln="$(grep -n '^deploy ' "$CALL_LOG" | head -n1 | cut -d: -f1)"
fleet_ln="$(grep -n '^fleet release --unit' "$CALL_LOG" | head -n1 | cut -d: -f1)"
((deploy_ln < fleet_ln)) || fail "deploy must execute before fleet release"

# 10. Idempotent re-run reports noop=true cleanly.
rm -f "$CALL_LOG"
printf '{"version":"%s"}' "$C2" >"$MOCK_CURL_BODY"
MOCK_FLEET_NOOP=true expect_exit 0 "idempotent noop" bash "$SCRIPT" "${base_args[@]}"
grep -q '"noop": true' "$TMP/last.out" || fail "expected noop true"

# 11. Prerelease channel calls `fleet pre-release` (never `fleet release`).
rm -f "$CALL_LOG"
printf '{"version":"%s"}' "$S1" >"$MOCK_CURL_BODY"
expect_exit 0 "prerelease channel" bash "$SCRIPT" \
  --unit fleet-hosted --sha "$S1" --artifact-digest "$DIGEST" \
  --channel prerelease --ref feat/side \
  --units-json "$UNITS_JSON" --repo-dir "$WORK_REPO" \
  --deploy-cmd "$TMP/stub-deploy" --curl-bin "$TMP/stub-curl" --fleet-bin "$TMP/stub-fleet" \
  --verify-attempts 1 --verify-delay-seconds 0
grep -q '^fleet pre-release ' "$CALL_LOG" || fail "expected fleet pre-release verb"

# 12. Default cf-worker-version-release.sh integration path (mock wrangler + curl).
rm -f "$CALL_LOG"
printf '{"version":"%s"}' "$C1" >"$MOCK_CURL_BODY"
cat >"$TMP/stub-wrangler" <<EOF
#!/usr/bin/env bash
echo "wrangler \$*" >>"$CALL_LOG"
if [[ \$1 == deployments && \$2 == status ]]; then
  echo '{"versions":[{"version_id":"11111111-1111-4111-8111-111111111111","percentage":100}]}'
  exit 0
fi
if [[ \$1 == versions && \$2 == upload ]]; then
  echo "Current Version ID: 33333333-3333-4333-8333-333333333333"
  exit 0
fi
if [[ \$1 == versions && \$2 == deploy ]]; then
  printf '{"version":"%s"}' "$C2" >"$MOCK_CURL_BODY"
  exit 0
fi
exit 0
EOF
chmod +x "$TMP/stub-wrangler"
expect_exit 0 "cf-worker-version-release.sh integration" bash "$SCRIPT" \
  --unit fleet-hosted --sha "$C2" --artifact-digest "$DIGEST" \
  --units-json "$UNITS_JSON" --repo-dir "$WORK_REPO" \
  --wrangler-bin "$TMP/stub-wrangler" --curl-bin "$TMP/stub-curl" --fleet-bin "$TMP/stub-fleet" \
  --attempts 2 --delay-seconds 0 --verify-attempts 2 --verify-delay-seconds 0
grep -q 'wrangler versions upload' "$CALL_LOG" || fail "expected wrangler versions upload"
grep -q 'wrangler versions deploy.*@0' "$CALL_LOG" || fail "expected 0% staging"
grep -q 'wrangler versions deploy 33333333-3333-4333-8333-333333333333@100' "$CALL_LOG" || fail "expected 100% promote"
grep -q '^fleet release --unit' "$CALL_LOG" || fail "expected fleet release after promote+verify"

echo "delivery-worker-release tests passed (12 cases)"
