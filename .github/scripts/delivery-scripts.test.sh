#!/usr/bin/env bash
# delivery-scripts.test.sh — Pure mock/unit contract tests for fleet-delivery helpers & workflow.
#
# Usage: bash .github/scripts/delivery-scripts.test.sh (no arguments).
#
# Every test names its oracle per doc/agents/testing-doctrine.md.
# Zero network calls, zero heavy builds, zero real secrets.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: delivery-scripts.test.sh (no arguments)" >&2
  exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
GATE="$ROOT/.github/scripts/delivery-gate.py"
BOOT="$ROOT/.github/scripts/delivery-bootstrap-fleet.sh"
PROMOTE="$ROOT/.github/scripts/delivery-promote-unit.sh"
TIMING="$ROOT/.github/scripts/delivery-timing-report.py"
WF="$ROOT/.github/workflows/fleet-delivery.yml"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

PASS=0
pass() {
  PASS=$((PASS + 1))
  printf 'PASS [%02d]: %s\n' "$PASS" "$1"
}
fail() {
  printf 'FAIL: %s\n' "$1" >&2
  exit 1
}

expect_exit() {
  local want="$1"
  local label="$2"
  shift 2
  set +e
  "$@" >"$TMP/last.out" 2>"$TMP/last.err"
  local got=$?
  set -e
  if [[ $got -ne $want ]]; then
    printf 'STDOUT:\n%s\nSTDERR:\n%s\n' "$(cat "$TMP/last.out")" "$(cat "$TMP/last.err")" >&2
    fail "$label (expected exit $want, got $got)"
  fi
}

# Build a small disposable git repo with linear commits A -> B and diverged C.
REPO="$TMP/repo"
mkdir -p "$REPO"
git -C "$REPO" init -q -b main
git -C "$REPO" config user.email "test@example.com"
git -C "$REPO" config user.name "Test User"
echo "a" >"$REPO/app.txt"
git -C "$REPO" add app.txt
git -C "$REPO" commit -q -m "commit A"
SHA_A="$(git -C "$REPO" rev-parse HEAD)"

echo "b" >"$REPO/app.txt"
git -C "$REPO" add app.txt
git -C "$REPO" commit -q -m "commit B"
SHA_B="$(git -C "$REPO" rev-parse HEAD)"
git -C "$REPO" update-ref refs/remotes/origin/main "$SHA_B"

git -C "$REPO" checkout -q -b feature "$SHA_A"
echo "c" >"$REPO/feat.txt"
git -C "$REPO" add feat.txt
git -C "$REPO" commit -q -m "commit C"
SHA_C="$(git -C "$REPO" rev-parse HEAD)"
git -C "$REPO" checkout -q main

# =========================================================================
# 1. delivery-gate.py tests
# =========================================================================

# Oracle: strict operator script contract (#3352) — unknown/missing/invalid args exit 2.
expect_exit 2 "gate rejects unknown flag" \
  python3 "$GATE" --event-name push --bogus-flag
expect_exit 2 "gate rejects pinned without --fleet-ref" \
  python3 "$GATE" --event-name workflow_dispatch --fleet-source pinned --repo-dir "$REPO" \
  --main-head-sha "$SHA_B" --resolved-sha "$SHA_B"
expect_exit 2 "gate rejects conflicting --environment and --channel" \
  python3 "$GATE" --event-name workflow_dispatch --environment production --channel staging \
  --repo-dir "$REPO" --main-head-sha "$SHA_B" --resolved-sha "$SHA_B"
expect_exit 2 "gate rejects invalid --batch-window-minutes" \
  python3 "$GATE" --event-name push --batch-window-minutes 0 --repo-dir "$REPO" \
  --main-head-sha "$SHA_B" --resolved-sha "$SHA_B"
expect_exit 2 "gate rejects duplicate option" \
  python3 "$GATE" --event-name push --event-name schedule --repo-dir "$REPO" \
  --main-head-sha "$SHA_B" --resolved-sha "$SHA_B"
pass "delivery-gate strict argument contract (exit 2)"

# Oracle: docs-only commit produces should_run=false, skip_reason=non-deployable-only.
printf 'doc/notes.md\nplanning/plan.md\nREADME.md\n' >"$TMP/docs-only.txt"
expect_exit 0 "gate skips docs-only commit" \
  python3 "$GATE" --event-name push --source-ref main --repo-dir "$REPO" \
  --main-head-sha "$SHA_B" --resolved-sha "$SHA_B" \
  --changed-files-file "$TMP/docs-only.txt" \
  --event-timestamp "2026-12-19T12:00:00Z" --now "2026-12-19T12:04:30Z"
python3 - <<'PY' "$TMP/last.out"
import json, sys
d = json.load(open(sys.argv[1]))
assert d["should_run"] is False, d
assert d["skip_reason"] == "non-deployable-only", d
assert d["queue_delay_s"] == 270, d
assert d["within_batch_window"] is True, d
PY
pass "delivery-gate skips docs-only push and separates queue_delay_s"

# Oracle: bot record commit touching only non-deployable paths skips as bot-record-commit.
expect_exit 0 "gate skips bot record commit" \
  python3 "$GATE" --event-name push --source-ref main --repo-dir "$REPO" \
  --main-head-sha "$SHA_B" --resolved-sha "$SHA_B" \
  --actor "github-actions[bot]" --commit-message "cf-worker release: record foo [skip delivery]" \
  --changed-files-file "$TMP/docs-only.txt"
python3 - <<'PY' "$TMP/last.out"
import json, sys
d = json.load(open(sys.argv[1]))
assert d["should_run"] is False and d["bot_only"] is True and d["skip_reason"] == "bot-record-commit", d
PY
pass "delivery-gate skips bot record commit"

# Oracle: unmapped code change is NEVER silently skipped (conservative selection).
printf 'some/new/unmapped-service/main.rs\n' >"$TMP/unmapped.txt"
expect_exit 0 "gate runs on unmapped code change" \
  python3 "$GATE" --event-name push --source-ref main --repo-dir "$REPO" \
  --main-head-sha "$SHA_B" --resolved-sha "$SHA_B" \
  --changed-files-file "$TMP/unmapped.txt" \
  --event-timestamp "2026-12-19T12:00:00Z" --now "2026-12-19T12:20:00Z"
python3 - <<'PY' "$TMP/last.out"
import json, sys
d = json.load(open(sys.argv[1]))
assert d["should_run"] is True and d["deployable_changed_count"] == 1, d
assert d["queue_delay_s"] == 1200 and d["within_batch_window"] is False, d
PY
pass "delivery-gate never silently skips unmapped change & flags window overrun"

# Oracle: already-processed SHA on schedule fallback exits early (should_run=false).
expect_exit 0 "gate skips already-processed schedule fallback" \
  python3 "$GATE" --event-name schedule --source-ref main --repo-dir "$REPO" \
  --main-head-sha "$SHA_B" --resolved-sha "$SHA_B" --processed-sha "$SHA_B" \
  --changed-files-file "$TMP/unmapped.txt"
python3 - <<'PY' "$TMP/last.out"
import json, sys
d = json.load(open(sys.argv[1]))
assert d["should_run"] is False and d["skip_reason"] == "already-processed", d
PY
pass "delivery-gate schedule fallback exits early when no pending work"

# Oracle: superseded push (older main SHA) skips so newer main run handles coalesced batch.
expect_exit 0 "gate coalesces superseded push" \
  python3 "$GATE" --event-name push --source-ref main --repo-dir "$REPO" \
  --main-head-sha "$SHA_B" --resolved-sha "$SHA_A" --requested-mode plan-only \
  --changed-files-file "$TMP/unmapped.txt"
python3 - <<'PY' "$TMP/last.out"
import json, sys
d = json.load(open(sys.argv[1]))
assert d["should_run"] is False and d["skip_reason"] == "superseded-by-newer-main", d
assert d["superseded_by"] == "$SHA_B" or len(d["superseded_by"]) == 40, d
PY
pass "delivery-gate coalesces superseded push"

# Oracle: production promote from non-main ref MUST be refused (exit 3).
expect_exit 3 "gate refuses production promote from non-main ref" \
  python3 "$GATE" --event-name workflow_dispatch --source-ref feature \
  --requested-mode promote --environment production --repo-dir "$REPO" \
  --main-head-sha "$SHA_B" --resolved-sha "$SHA_C"
python3 - <<'PY' "$TMP/last.out"
import json, sys
d = json.load(open(sys.argv[1]))
assert d["blocked"] is True and d["should_run"] is False and "production-ref-guard" in d["skip_reason"], d
PY
pass "delivery-gate blocks non-main production promote (exit 3)"

# Oracle: non-main plan-only and non-main staging promote are explicitly allowed.
expect_exit 0 "gate allows non-main plan-only" \
  python3 "$GATE" --event-name workflow_dispatch --source-ref feature \
  --requested-mode plan-only --environment production --repo-dir "$REPO" \
  --main-head-sha "$SHA_B" --resolved-sha "$SHA_C"
expect_exit 0 "gate allows non-main staging promote" \
  python3 "$GATE" --event-name workflow_dispatch --source-ref feature \
  --requested-mode promote --environment staging --repo-dir "$REPO" \
  --main-head-sha "$SHA_B" --resolved-sha "$SHA_C"
pass "delivery-gate allows non-main plan-only and staging promote"

# =========================================================================
# 2. delivery-bootstrap-fleet.sh tests
# =========================================================================

# Oracle: strict arg contract — exit 2 on unknown/missing/invalid options.
expect_exit 2 "bootstrap rejects missing --mode" bash "$BOOT"
expect_exit 2 "bootstrap rejects unknown flag" bash "$BOOT" --mode latest-verified --nope
expect_exit 2 "bootstrap rejects pinned without --fleet-ref" bash "$BOOT" --mode pinned
expect_exit 2 "bootstrap rejects bad sha256 pin" bash "$BOOT" --mode latest-verified --expected-sha256 nothex
expect_exit 2 "bootstrap rejects --opt=val form" bash "$BOOT" --mode=latest-verified
pass "delivery-bootstrap-fleet strict argument contract (exit 2)"

# Create mock Fleet binary + sidecar + fake gh/curl.
MOCK_DIR="$TMP/mock"
mkdir -p "$MOCK_DIR/bin" "$MOCK_DIR/assets"
printf '#!/usr/bin/env bash\necho mock-fleet\n' >"$MOCK_DIR/assets/fleet-x86_64-linux-musl"
GOOD_SHA="$(sha256sum "$MOCK_DIR/assets/fleet-x86_64-linux-musl" | awk '{print $1}')"
printf '%s  fleet-x86_64-linux-musl\n' "$GOOD_SHA" >"$MOCK_DIR/assets/fleet-x86_64-linux-musl.sha256"
BAD_SHA="0000000000000000000000000000000000000000000000000000000000000000"

cat >"$MOCK_DIR/bin/fake-gh" <<EOF
#!/usr/bin/env bash
set -euo pipefail
case "\$*" in
  *releases?per_page=100*)
    cat <<'JSON'
[
  {
    "tag_name": "fleet/v0.2.0",
    "draft": false,
    "published_at": "2026-12-19T10:00:00Z",
    "target_commitish": "${SHA_B}",
    "assets": [
      {"name": "fleet-x86_64-linux-musl", "state": "uploaded", "digest": "sha256:${GOOD_SHA}", "browser_download_url": "file://${MOCK_DIR}/assets/fleet-x86_64-linux-musl"},
      {"name": "fleet-x86_64-linux-musl.sha256", "state": "uploaded", "browser_download_url": "file://${MOCK_DIR}/assets/fleet-x86_64-linux-musl.sha256"}
    ]
  }
]
JSON
    ;;
  *releases/tags/fleet/v0.2.0*)
    cat <<'JSON'
{
  "tag_name": "fleet/v0.2.0",
  "draft": false,
  "target_commitish": "${SHA_B}",
  "assets": [
    {"name": "fleet-x86_64-linux-musl", "digest": "sha256:${GOOD_SHA}", "browser_download_url": "file://${MOCK_DIR}/assets/fleet-x86_64-linux-musl"},
    {"name": "fleet-x86_64-linux-musl.sha256", "browser_download_url": "file://${MOCK_DIR}/assets/fleet-x86_64-linux-musl.sha256"}
  ]
}
JSON
    ;;
  *releases/tags/bad-digest*)
    cat <<'JSON'
{
  "tag_name": "bad-digest",
  "draft": false,
  "target_commitish": "${SHA_B}",
  "assets": [
    {"name": "fleet-x86_64-linux-musl", "digest": "sha256:${BAD_SHA}", "browser_download_url": "file://${MOCK_DIR}/assets/fleet-x86_64-linux-musl"},
    {"name": "fleet-x86_64-linux-musl.sha256", "browser_download_url": "file://${MOCK_DIR}/assets/fleet-x86_64-linux-musl.sha256"}
  ]
}
JSON
    ;;
  *)
    exit 1
    ;;
esac
EOF
chmod +x "$MOCK_DIR/bin/fake-gh"

cat >"$MOCK_DIR/bin/fake-curl" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
out=""
url=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    -*) shift ;;
    *) url="$1"; shift ;;
  esac
done
cp "${url#file://}" "$out"
EOF
chmod +x "$MOCK_DIR/bin/fake-curl"

# Oracle: latest-verified resolves fleet/v0.2.0, verifies sidecar+API digest, and never leaks secrets.
SECRET_SENTINEL="SUPER_SECRET_SENTINEL_XYZ123"
expect_exit 0 "bootstrap latest-verified succeeds" \
  env BWS_ACCESS_TOKEN="$SECRET_SENTINEL" OP_SERVICE_ACCOUNT_TOKEN="$SECRET_SENTINEL" \
  bash "$BOOT" --mode latest-verified --dest-dir "$TMP/boot-out" \
  --gh-bin "$MOCK_DIR/bin/fake-gh" --curl-bin "$MOCK_DIR/bin/fake-curl" \
  --out-json "$TMP/boot.json"
if grep -q "$SECRET_SENTINEL" "$TMP/last.out" "$TMP/last.err" "$TMP/boot.json"; then
  fail "bootstrap leaked secret sentinel!"
fi
python3 - <<'PY' "$TMP/boot.json" "$GOOD_SHA"
import json, sys
d = json.load(open(sys.argv[1]))
assert d["schema"] == "fleet-bootstrap/v1", d
assert d["tag"] == "fleet/v0.2.0", d
assert d["sha256"] == sys.argv[2], d
assert d["credentials_mode"] == "two-secret", d
PY
pass "delivery-bootstrap-fleet latest-verified verifies digest & never leaks secrets"

# Oracle: API digest mismatch MUST be refused (exit 3).
expect_exit 3 "bootstrap refuses API digest mismatch" \
  bash "$BOOT" --mode pinned --fleet-ref bad-digest --dest-dir "$TMP/boot-bad" \
  --gh-bin "$MOCK_DIR/bin/fake-gh" --curl-bin "$MOCK_DIR/bin/fake-curl"
pass "delivery-bootstrap-fleet refuses mismatched API digest (exit 3)"

# Oracle: current-ref-artifact succeeds with valid sidecar and refuses when missing.
expect_exit 0 "bootstrap current-ref-artifact succeeds" \
  bash "$BOOT" --mode current-ref-artifact --artifact-dir "$MOCK_DIR/assets" \
  --dest-dir "$TMP/boot-art" --out-json "$TMP/boot-art.json"
expect_exit 3 "bootstrap current-ref-artifact refuses missing binary" \
  bash "$BOOT" --mode current-ref-artifact --artifact-dir "$TMP/empty-dir" \
  --dest-dir "$TMP/boot-art2"
pass "delivery-bootstrap-fleet current-ref-artifact verifies & refuses missing"

# Oracle: build-ref-remotely uses verified bootstrap binary and verifies produced artifact digest.
expect_exit 0 "bootstrap build-ref-remotely succeeds with verified bootstrap" \
  bash "$BOOT" --mode build-ref-remotely --fleet-ref "feat/next" \
  --bootstrap-bin "$MOCK_DIR/assets/fleet-x86_64-linux-musl" \
  --bootstrap-sha256 "$GOOD_SHA" \
  --dest-dir "$TMP/boot-rem" \
  --remote-build-cmd "cp \"\$BOOTSTRAP_FLEET_BIN\" \"\$OUT_BIN_PATH\" && printf '%s  fleet-x86_64-linux-musl\n' \"\$BOOTSTRAP_FLEET_SHA256\" > \"\$OUT_SIDECAR_PATH\"" \
  --out-json "$TMP/boot-rem.json"
expect_exit 3 "bootstrap build-ref-remotely refuses unverified bootstrap digest" \
  bash "$BOOT" --mode build-ref-remotely --fleet-ref "feat/next" \
  --bootstrap-bin "$MOCK_DIR/assets/fleet-x86_64-linux-musl" \
  --bootstrap-sha256 "$BAD_SHA" \
  --dest-dir "$TMP/boot-rem2" \
  --remote-build-cmd "true"
pass "delivery-bootstrap-fleet build-ref-remotely enforces verified bootstrap"

# =========================================================================
# 3. delivery-promote-unit.sh tests
# =========================================================================

ART="$TMP/unit-a.bin"
printf 'artifact-payload-a\n' >"$ART"
ART_HEX="$(sha256sum "$ART" | awk '{print $1}')"
ART_DIGEST="sha256:${ART_HEX}"
OTHER_DIGEST="sha256:${BAD_SHA}"

EV_PASS="$TMP/ev-pass.json"
cat >"$EV_PASS" <<EOF
{
  "unit": "unit-a",
  "sha": "${SHA_B}",
  "input_hash": "sha256:${ART_HEX}",
  "artifact_digest": "${ART_DIGEST}",
  "status": "pass",
  "checks": [{"name": "test: unit-a", "conclusion": "success", "head_sha": "${SHA_B}", "run_url": "https://example/run/1"}]
}
EOF

EV_STALE="$TMP/ev-stale.json"
sed "s/${SHA_B}/${SHA_A}/g" "$EV_PASS" >"$EV_STALE"

EV_FAIL="$TMP/ev-fail.json"
sed 's/"conclusion": "success"/"conclusion": "failure"/' "$EV_PASS" >"$EV_FAIL"

PLAN="$TMP/plan.json"
cat >"$PLAN" <<EOF
{
  "schema": "deploy-plan/v1",
  "batch_sha": "${SHA_B}",
  "units": [
    {"id": "dep-fail", "status": "select", "requires": [], "blocked_by": []},
    {"id": "unit-blocked", "status": "select", "requires": ["dep-fail"], "blocked_by": []},
    {"id": "unit-a", "status": "select", "requires": [], "blocked_by": []}
  ]
}
EOF

BRES="$TMP/build-results"
mkdir -p "$BRES"
cat >"$BRES/dep-fail.json" <<EOF
{"unit":"dep-fail","sha":"${SHA_B}","status":"fail"}
EOF

FLEET_CALL_LOG="$TMP/fleet.calls"
FLEET_ATTEMPT_LOG="$TMP/fleet.attempt_calls"
FLEET_EV_COPY="$TMP/fleet.last_ev.json"
FLEET_ATTEMPT_FILE="$TMP/fleet.attempts"
echo "0" >"$FLEET_ATTEMPT_FILE"
cat >"$MOCK_DIR/bin/fake-fleet" <<EOF
#!/usr/bin/env bash
set -euo pipefail
echo "\$*" >>"$FLEET_CALL_LOG"
if [[ "\${1:-}" == "release" && "\${2:-}" == "attempt" ]]; then
  echo "\$*" >>"$FLEET_ATTEMPT_LOG"
  printf '{"ok":true,"ledger_tip":"deadbeef"}\n'
  exit 0
fi
# Capture normalized --evidence JSON passed to fleet release / pre-release.
prev=""
for tok in "\$@"; do
  if [[ "\$prev" == "--evidence" && -f "\$tok" ]]; then
    cp "\$tok" "$FLEET_EV_COPY"
  fi
  prev="\$tok"
done
count="\$(cat "$FLEET_ATTEMPT_FILE")"
count=\$((count + 1))
echo "\$count" >"$FLEET_ATTEMPT_FILE"
if [[ "\${FAKE_FLEET_RETRY_ONCE:-0}" == "1" && \$count -eq 1 ]]; then
  exit 4
fi
if [[ -n "\${FAKE_FLEET_EXIT:-}" ]]; then
  exit "\$FAKE_FLEET_EXIT"
fi
if [[ "\${1:-}" == "pre-release" ]]; then
  printf '{"schema":"fleet-release-result/v1","noop":false,"dry_run":false,"kind":"feature","sha":"%s","deploy_id":"0123456789abcdef","seq":1,"repo_tag":"repo/v0.1.0-dev.1+%s","unit_tags":{},"prerelease_tags":{"unit-a":"unit-a/v0.1.0-dev.1+%s"},"skipped_unchanged":[],"already_released":{},"release_urls":{"unit-a/v0.1.0-dev.1+%s":"https://github.com/developing-today/code/releases/tag/unit-a/v0.1.0-dev.1"},"ledger_tip":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","attempts":%d,"tags_landed":true,"github_converged":true}\n' "${SHA_B}" "${SHA_B:0:7}" "${SHA_B:0:7}" "${SHA_B:0:7}" "\$count"
else
  printf '{"schema":"fleet-release-result/v1","noop":false,"dry_run":false,"kind":"standard","sha":"%s","deploy_id":"0123456789abcdef","seq":1,"repo_tag":"repo/v0.1.0","unit_tags":{"unit-a":"unit-a/v0.1.0"},"prerelease_tags":{},"skipped_unchanged":[],"already_released":{},"release_urls":{"unit-a/v0.1.0":"https://github.com/developing-today/code/releases/tag/unit-a/v0.1.0"},"ledger_tip":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","attempts":%d,"tags_landed":true,"github_converged":true}\n' "${SHA_B}" "\$count"
fi
EOF
chmod +x "$MOCK_DIR/bin/fake-fleet"

# Oracle: strict arg contract — exit 2 on unknown/missing/bad values.
expect_exit 2 "promote rejects missing required args" bash "$PROMOTE"
expect_exit 2 "promote rejects unknown flag" bash "$PROMOTE" --bogus
expect_exit 2 "promote rejects non-40hex sha" \
  bash "$PROMOTE" --unit unit-a --sha deadbeef --environment production \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS"
pass "delivery-promote-unit strict argument contract (exit 2)"

# Oracle: production non-main ref guard refuses WITHOUT invoking fleet.
: >"$FLEET_CALL_LOG"
expect_exit 3 "promote refuses non-main production" \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref feature --main-head-sha "$SHA_B" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet"
[[ ! -s $FLEET_CALL_LOG ]] || fail "fake-fleet was called despite production guard!"
pass "delivery-promote-unit blocks non-main production without calling fleet"

# Oracle: stale evidence SHA refuses WITHOUT invoking fleet.
: >"$FLEET_CALL_LOG"
expect_exit 3 "promote refuses stale evidence SHA" \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_STALE" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet"
[[ ! -s $FLEET_CALL_LOG ]] || fail "fake-fleet was called despite stale evidence!"
pass "delivery-promote-unit refuses stale evidence SHA"

# Oracle: failing check in evidence refuses WITHOUT invoking fleet.
: >"$FLEET_CALL_LOG"
expect_exit 3 "promote refuses failing check" \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_FAIL" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet"
[[ ! -s $FLEET_CALL_LOG ]] || fail "fake-fleet was called despite failing check!"
pass "delivery-promote-unit refuses failing check evidence"

# Oracle: artifact digest mismatch refuses WITHOUT invoking fleet.
: >"$FLEET_CALL_LOG"
expect_exit 3 "promote refuses artifact digest mismatch" \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" \
  --artifact "$ART" --artifact-digest "$OTHER_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet"
[[ ! -s $FLEET_CALL_LOG ]] || fail "fake-fleet was called despite digest mismatch!"
pass "delivery-promote-unit refuses artifact digest mismatch"

# Oracle: dependency failure isolation — dependent blocked (exit 3), independent released (exit 0).
EV_BLOCKED="$TMP/ev-blocked.json"
sed 's/"unit-a"/"unit-blocked"/g' "$EV_PASS" >"$EV_BLOCKED"
: >"$FLEET_CALL_LOG"
expect_exit 3 "promote blocks unit whose dependency failed" \
  bash "$PROMOTE" --unit unit-blocked --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" \
  --plan "$PLAN" --build-results-dir "$BRES" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_BLOCKED" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet"
[[ ! -s $FLEET_CALL_LOG ]] || fail "fake-fleet was called for blocked dependent!"

echo "0" >"$FLEET_ATTEMPT_FILE"
expect_exit 0 "promote releases independent unit despite sibling failure" \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" --repo-dir "$REPO" \
  --plan "$PLAN" --build-results-dir "$BRES" \
  --last-deployed-sha "$SHA_A" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet" \
  --idempotency-state "$TMP/idem.json" \
  --out-json "$TMP/res-a.json"
pass "delivery-promote-unit isolates failing dependency from independent unit"

# Oracle: idempotent retry returns noop=true and does NOT invoke fleet a second time.
: >"$FLEET_CALL_LOG"
expect_exit 0 "promote idempotent retry succeeds as noop" \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" --repo-dir "$REPO" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet" \
  --idempotency-state "$TMP/idem.json" \
  --out-json "$TMP/res-a-retry.json"
[[ ! -s $FLEET_CALL_LOG ]] || fail "fake-fleet was called on idempotent retry!"
python3 - <<'PY' "$TMP/res-a-retry.json"
import json, sys
d = json.load(open(sys.argv[1]))
assert d["outcome"] == "released" and d["noop"] is True, d
PY
pass "delivery-promote-unit idempotent retry returns noop without second release"

# Oracle: ancestry guard — older/diverged SHA MUST be refused when newer SHA is deployed.
EV_A="$TMP/ev-a.json"
sed "s/${SHA_B}/${SHA_A}/g" "$EV_PASS" >"$EV_A"
: >"$FLEET_CALL_LOG"
expect_exit 3 "promote refuses ancestry regression (older sha)" \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_A" --environment staging \
  --repo-dir "$REPO" --last-deployed-sha "$SHA_B" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_A" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet"
[[ ! -s $FLEET_CALL_LOG ]] || fail "fake-fleet was called on ancestry regression!"
pass "delivery-promote-unit ancestry guard refuses older SHA"

# Oracle: retryable exit 4 retries and succeeds; refusal exit 3 does NOT retry.
echo "0" >"$FLEET_ATTEMPT_FILE"
expect_exit 0 "promote retries fleet exit 4 and succeeds" \
  env FAKE_FLEET_RETRY_ONCE=1 \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet" --retry-base-seconds 0 --max-attempts 3
[[ "$(cat "$FLEET_ATTEMPT_FILE")" == "2" ]] || fail "expected 2 attempts on retryable exit 4"

echo "0" >"$FLEET_ATTEMPT_FILE"
expect_exit 3 "promote does not retry fleet refusal exit 3" \
  env FAKE_FLEET_EXIT=3 \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet" --retry-base-seconds 0 --max-attempts 3
[[ "$(cat "$FLEET_ATTEMPT_FILE")" == "1" ]] || fail "expected 1 attempt on refusal exit 3"
pass "delivery-promote-unit retries exit 4 only, never exit 3"

# Oracle: live verify failure marks outcome=verify-failed, writes fix-forward note, exits 1 (never green).
echo "0" >"$FLEET_ATTEMPT_FILE"
expect_exit 1 "promote fails loudly when live verify fails" \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet" \
  --verify-cmd "echo wrong-version; exit 1" \
  --fix-forward-on-verify-fail \
  --out-json "$TMP/res-vfail.json"
python3 - <<'PY' "$TMP/res-vfail.json"
import json, sys
d = json.load(open(sys.argv[1]))
assert d["outcome"] == "verify-failed", d
assert d["live_verify"]["ok"] is False, d
assert "Fix-forward required" in d["fix_forward"], d
PY
pass "delivery-promote-unit marks verify-failed + fix-forward guidance (exit 1)"

# Oracle: --dry-run passes --dry-run to fleet and skips verify mutations.
echo "0" >"$FLEET_ATTEMPT_FILE"
: >"$FLEET_CALL_LOG"
expect_exit 0 "promote dry-run succeeds" \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet" --dry-run \
  --verify-cmd "exit 99"
grep -q -- "--dry-run" "$FLEET_CALL_LOG" || fail "expected --dry-run forwarded to fleet"
pass "delivery-promote-unit honours --dry-run on every path"

# Oracle: M2 alignment (legacy path) — normalized fleet-release-evidence/v1 envelope, github-release/release-asset mapping, release_urls/ledger_tip parsing, and integer run.id.
echo "0" >"$FLEET_ATTEMPT_FILE"
: >"$FLEET_CALL_LOG"
: >"$FLEET_ATTEMPT_LOG"
rm -f "$FLEET_EV_COPY"
expect_exit 0 "promote (legacy) emits M2 fleet-release-evidence/v1 and parses release_urls/ledger_tip" \
  bash "$PROMOTE" --legacy-promote --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" --repo-dir "$REPO" \
  --dest-class github-release --artifact-type release-asset --verify-kind asset-sha \
  --run-id 12345 --run-attempt 2 --run-url "https://example/run/12345" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet" --out-json "$TMP/res-m2.json"
python3 - <<'PY' "$FLEET_EV_COPY" "$TMP/res-m2.json" "$SHA_B"
import json, sys
ev = json.load(open(sys.argv[1]))
res = json.load(open(sys.argv[2]))
assert ev["schema"] == "fleet-release-evidence/v1", ev
assert ev["outcome"] == "success", ev
assert ev["destination"] == {"class": "release-asset", "env": "production", "channel": None}, ev
assert ev["run"] == {"id": 12345, "attempt": 2, "url": "https://example/run/12345"}, ev
assert ev["checks"][0]["required"] is True, ev
assert ev["live_verify"] is None, ev
assert res["destination"]["env"] == "production", res
assert res["run"]["id"] == 12345, res
assert res["evidence_ledger_ref"] == "a" * 40, res
assert res["destination"]["ref"].endswith("/releases/tag/unit-a/v0.1.0"), res
PY
pass "delivery-promote-unit (legacy) emits M2 fleet-release-evidence/v1 & parses release_urls/ledger_tip"

# Oracle: M2 alignment (legacy path) — cloudflare-worker keeps destination.class without fabricating live_verify.ok=true.
echo "0" >"$FLEET_ATTEMPT_FILE"
rm -f "$FLEET_EV_COPY"
expect_exit 0 "promote (legacy) preserves cloudflare-worker class without fabricating live_verify" \
  bash "$PROMOTE" --legacy-promote --unit unit-a --sha "$SHA_B" --environment staging \
  --dest-class cloudflare-worker --artifact-type worker-version --verify-kind http-version \
  --verify-expect source_sha \
  --verify-cmd "echo verified-$SHA_B" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet" --out-json "$TMP/res-worker.json"
python3 - <<'PY' "$FLEET_EV_COPY" "$TMP/res-worker.json" "$SHA_B"
import json, sys
ev = json.load(open(sys.argv[1]))
res = json.load(open(sys.argv[2]))
assert ev["destination"]["class"] == "cloudflare-worker", ev
assert ev["live_verify"] is None, ev
assert res["live_verify"]["expect"] == sys.argv[3], res
PY
pass "delivery-promote-unit (legacy) never fabricates live_verify & resolves source_sha"

# Oracle: M2 alignment (legacy path) — prerelease environment invokes `fleet pre-release` and records prerelease_tags.
echo "0" >"$FLEET_ATTEMPT_FILE"
: >"$FLEET_CALL_LOG"
expect_exit 0 "promote (legacy) prerelease invokes fleet pre-release" \
  bash "$PROMOTE" --legacy-promote --unit unit-a --sha "$SHA_B" --environment prerelease \
  --channel prerelease --dest-class github-release --artifact-type release-asset \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet" --out-json "$TMP/res-pre.json"
grep -q "^pre-release " "$FLEET_CALL_LOG" || fail "expected fleet pre-release invocation"
python3 - <<'PY' "$TMP/res-pre.json"
import json, sys
res = json.load(open(sys.argv[1]))
assert res["tag"].startswith("unit-a/v0.1.0-dev.1+"), res
assert res["destination"]["channel"] == "prerelease", res
PY
pass "delivery-promote-unit (legacy) invokes fleet pre-release for prerelease env"

# Oracle: M2 alignment — verify failure records failed attempt via `fleet release attempt`.
echo "0" >"$FLEET_ATTEMPT_FILE"
: >"$FLEET_ATTEMPT_LOG"
expect_exit 1 "promote records failed attempt on verify failure" \
  bash "$PROMOTE" --unit unit-a --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" --batch-id "batch-1" \
  --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_PASS" \
  --fleet-bin "$MOCK_DIR/bin/fake-fleet" \
  --verify-cmd "exit 1"
grep -q "^release attempt --unit unit-a --sha ${SHA_B} --outcome failed " "$FLEET_ATTEMPT_LOG" || fail "expected fleet release attempt on verify failure"
grep -q -- "--batch batch-1" "$FLEET_ATTEMPT_LOG" || fail "expected --batch on fleet release attempt"
pass "delivery-promote-unit records failed attempt via M2 fleet release attempt"

# Oracle: M5 wiring — cloudflare-worker delegates deploy -> live /version verify -> fleet release
# to delivery-worker-release.sh; never fabricates live_verify.ok=true; exits 1 on verify-failed without tagging.
UNITS_JSON_REAL="$ROOT/deploy/units.json"
EV_WORKER="$TMP/ev-worker.json"
sed 's/"unit-a"/"fleet-hosted"/g' "$EV_PASS" >"$EV_WORKER"
M5_LOG="$TMP/m5-worker.log"
M5_BODY="$TMP/m5-worker-body.json"
M5_EV="$TMP/m5-worker-ev.json"

cat >"$MOCK_DIR/bin/m5-deploy" <<EOF
#!/usr/bin/env bash
set -euo pipefail
echo "deploy \$*" >>"$M5_LOG"
out=""
while [[ \$# -gt 0 ]]; do
  if [[ \$1 == "--github-output" ]]; then out="\$2"; shift 2; else shift; fi
done
if [[ -n \$out ]]; then
  echo "version_id=33333333-3333-4333-8333-333333333333" >>"\$out"
fi
printf '%s' "\${MOCK_SERVING_AFTER_DEPLOY}" >"$M5_BODY"
EOF
chmod +x "$MOCK_DIR/bin/m5-deploy"

cat >"$MOCK_DIR/bin/m5-curl" <<EOF
#!/usr/bin/env bash
set -euo pipefail
echo "curl \$*" >>"$M5_LOG"
cat "$M5_BODY"
EOF
chmod +x "$MOCK_DIR/bin/m5-curl"

cat >"$MOCK_DIR/bin/m5-fleet" <<EOF
#!/usr/bin/env bash
set -euo pipefail
echo "fleet \$*" >>"$M5_LOG"
if [[ "\${1:-}" == "release" && "\${2:-}" == "attempt" ]]; then
  printf '{"ok":true,"ledger_tip":"deadbeef"}\n'
  exit 0
fi
if [[ -n "\${MOCK_M5_FLEET_EXIT:-}" ]]; then
  exit "\$MOCK_M5_FLEET_EXIT"
fi
unit=""
sha=""
prev=""
for tok in "\$@"; do
  if [[ "\$prev" == "--unit" ]]; then unit="\$tok"; fi
  if [[ "\$prev" == "--sha" ]]; then sha="\$tok"; fi
  if [[ "\$prev" == "--evidence" && -f "\$tok" ]]; then cp "\$tok" "$M5_EV"; fi
  prev="\$tok"
done
printf '{"schema":"fleet-release-result/v1","noop":false,"dry_run":false,"kind":"unit-release","sha":"%s","deploy_id":"0123456789abcdef","seq":1,"repo_tag":null,"unit_tags":{"%s":"%s/v0.2.0"},"prerelease_tags":{},"skipped_unchanged":[],"already_released":{},"release_urls":{"%s/v0.2.0":"https://github.com/developing-today/code/releases/tag/%s/v0.2.0"},"ledger_tip":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","attempts":1,"tags_landed":true,"github_converged":true}\n' "\$sha" "\$unit" "\$unit" "\$unit" "\$unit"
EOF
chmod +x "$MOCK_DIR/bin/m5-fleet"

: >"$M5_LOG"
rm -f "$M5_EV"
printf '{"version":"%s"}\n' "$SHA_A" >"$M5_BODY"
expect_exit 0 "promote delegates cloudflare-worker to delivery-worker-release.sh" \
  env MOCK_SERVING_AFTER_DEPLOY="{\"version\":\"${SHA_B}\"}" \
  bash "$PROMOTE" --unit fleet-hosted --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" --repo-dir "$REPO" \
  --units-json "$UNITS_JSON_REAL" --last-deployed-sha "$SHA_A" \
  --dest-class cloudflare-worker --artifact-type worker-version --verify-kind http-version \
  --verify-url "https://fleet-hosted.developing-today.workers.dev/version" \
  --verify-expect source_sha --verify-attempts 1 --verify-delay-seconds 0 \
  --batch-id "batch-w1" --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_WORKER" \
  --deploy-cmd "$MOCK_DIR/bin/m5-deploy" --curl-bin "$MOCK_DIR/bin/m5-curl" \
  --fleet-bin "$MOCK_DIR/bin/m5-fleet" --out-json "$TMP/res-m5-worker.json"
python3 - <<'PY' "$M5_LOG" "$M5_EV" "$TMP/res-m5-worker.json" "$SHA_B"
import json, sys
lines = open(sys.argv[1]).read().splitlines()
deploy_idx = next(i for i, l in enumerate(lines) if l.startswith("deploy "))
curl_idx = next(i for i, l in enumerate(lines) if l.startswith("curl "))
fleet_idx = next(i for i, l in enumerate(lines) if l.startswith("fleet release "))
assert deploy_idx < curl_idx < fleet_idx, lines
ev = json.load(open(sys.argv[2]))
assert ev["destination"]["class"] == "cloudflare-worker", ev
assert ev["live_verify"]["ok"] is True and ev["live_verify"]["observed"] == sys.argv[4], ev
res = json.load(open(sys.argv[3]))
assert res["adapter"] == "delivery-worker-release.sh", res
assert res["outcome"] == "released" and res["tag"] == "fleet-hosted/v0.2.0", res
assert res["version_id"] == "33333333-3333-4333-8333-333333333333", res
assert res["live_verify"]["ok"] is True and res["live_verify"]["observed"] == sys.argv[4], res
PY
pass "delivery-promote-unit delegates cloudflare-worker (deploy -> live verify -> fleet release)"

# Oracle: M5 wiring — cloudflare-worker verify failure exits 1, never calls fleet release, records failed attempt.
: >"$M5_LOG"
printf '{"version":"%s"}\n' "$SHA_A" >"$M5_BODY"
expect_exit 1 "promote cloudflare-worker verify-failed exits 1 without tagging" \
  env MOCK_SERVING_AFTER_DEPLOY="{\"version\":\"${SHA_A}\"}" \
  bash "$PROMOTE" --unit fleet-hosted --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" --repo-dir "$REPO" \
  --units-json "$UNITS_JSON_REAL" --last-deployed-sha "$SHA_A" \
  --dest-class cloudflare-worker --artifact-type worker-version --verify-kind http-version \
  --verify-url "https://fleet-hosted.developing-today.workers.dev/version" \
  --verify-attempts 1 --verify-delay-seconds 0 \
  --batch-id "batch-w2" --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_WORKER" \
  --deploy-cmd "$MOCK_DIR/bin/m5-deploy" --curl-bin "$MOCK_DIR/bin/m5-curl" \
  --fleet-bin "$MOCK_DIR/bin/m5-fleet" --out-json "$TMP/res-m5-worker-vfail.json"
if grep -q "^fleet release --unit " "$M5_LOG"; then
  fail "fleet release must NOT run when live /version verify failed!"
fi
grep -q "^fleet release attempt --unit fleet-hosted " "$M5_LOG" || fail "expected failed attempt recorded"
python3 - <<'PY' "$TMP/res-m5-worker-vfail.json" "$SHA_A"
import json, sys
res = json.load(open(sys.argv[1]))
assert res["adapter"] == "delivery-worker-release.sh", res
assert res["outcome"] == "verify-failed", res
assert res["live_verify"]["ok"] is False and res["live_verify"]["observed"] == sys.argv[2], res
assert res["tag"] is None, res
assert res["fix_forward"], res
PY
pass "delivery-promote-unit cloudflare-worker verify-failed exits 1 without minting tag"

# Oracle: M5 wiring — cloudflare-worker --dry-run does not deploy/tag and never fabricates live_verify.ok=true.
: >"$M5_LOG"
expect_exit 0 "promote cloudflare-worker dry-run succeeds without side effects" \
  bash "$PROMOTE" --unit fleet-hosted --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" --repo-dir "$REPO" \
  --units-json "$UNITS_JSON_REAL" --last-deployed-sha "$SHA_A" \
  --dest-class cloudflare-worker --artifact-type worker-version --verify-kind http-version \
  --verify-url "https://fleet-hosted.developing-today.workers.dev/version" \
  --dry-run --artifact "$ART" --artifact-digest "$ART_DIGEST" --evidence "$EV_WORKER" \
  --deploy-cmd "$MOCK_DIR/bin/m5-deploy" --curl-bin "$MOCK_DIR/bin/m5-curl" \
  --fleet-bin "$MOCK_DIR/bin/m5-fleet" --out-json "$TMP/res-m5-worker-dry.json"
[[ ! -s $M5_LOG ]] || fail "dry-run must not call deploy/curl/fleet!"
python3 - <<'PY' "$TMP/res-m5-worker-dry.json"
import json, sys
res = json.load(open(sys.argv[1]))
assert res["adapter"] == "delivery-worker-release.sh", res
assert res["live_verify"] is None, res
assert res["tag"] is None, res
PY
pass "delivery-promote-unit cloudflare-worker dry-run never fabricates live_verify.ok=true"

# Oracle: M5 wiring — github-release (binary-only) delegates to delivery-binary-release.sh
# (digest verify -> fleet release -> idempotent upload + API digest verify, NO install).
EV_BIN="$TMP/ev-mcpx.json"
sed 's/"unit-a"/"mcpx"/g' "$EV_PASS" >"$EV_BIN"
ART_SHA_FILE="${ART}.sha256"
printf '%s  unit-a.bin\n' "$ART_HEX" >"$ART_SHA_FILE"
M5_BIN_LOG="$TMP/m5-bin.log"
M5_BIN_EV="$TMP/m5-bin-ev.json"
M5_GH_STATE="$TMP/m5-gh-rel.json"
rm -f "$M5_GH_STATE"

cat >"$MOCK_DIR/bin/m5-bin-fleet" <<EOF
#!/usr/bin/env bash
set -euo pipefail
echo "fleet \$*" >>"$M5_BIN_LOG"
if [[ -n "\${MOCK_M5_BIN_FLEET_EXIT:-}" ]]; then
  exit "\$MOCK_M5_BIN_FLEET_EXIT"
fi
unit=""
sha=""
prev=""
for tok in "\$@"; do
  if [[ "\$prev" == "--unit" ]]; then unit="\$tok"; fi
  if [[ "\$prev" == "--sha" ]]; then sha="\$tok"; fi
  if [[ "\$prev" == "--evidence" && -f "\$tok" ]]; then cp "\$tok" "$M5_BIN_EV"; fi
  prev="\$tok"
done
printf '{"schema":"fleet-release-result/v1","noop":false,"dry_run":false,"kind":"unit-release","sha":"%s","deploy_id":"0123456789abcdef","seq":1,"repo_tag":null,"unit_tags":{"%s":"%s/v0.3.0"},"prerelease_tags":{},"skipped_unchanged":[],"already_released":{},"release_urls":{"%s/v0.3.0":"https://github.com/developing-today/code/releases/tag/%s/v0.3.0"},"ledger_tip":"cccccccccccccccccccccccccccccccccccccccc","attempts":1,"tags_landed":true,"github_converged":true}\n' "\$sha" "\$unit" "\$unit" "\$unit" "\$unit"
EOF
chmod +x "$MOCK_DIR/bin/m5-bin-fleet"

cat >"$MOCK_DIR/bin/m5-gh" <<EOF
#!/usr/bin/env bash
set -euo pipefail
echo "gh \$*" >>"$M5_BIN_LOG"
if [[ "\$1" == "api" ]]; then
  if [[ -f "$M5_GH_STATE" ]]; then
    cat "$M5_GH_STATE"
    exit 0
  fi
  exit 1
elif [[ "\$1" == "release" && "\$2" == "create" ]]; then
  tag="\$3"
  printf '{"tag_name":"%s","assets":[]}\n' "\$tag" >"$M5_GH_STATE"
  exit 0
elif [[ "\$1" == "release" && "\$2" == "upload" ]]; then
  python3 - "$M5_GH_STATE" "\${@:4}" <<'PY'
import hashlib, json, sys
from pathlib import Path
state = Path(sys.argv[1])
rel = json.loads(state.read_text(encoding="utf-8"))
assets = rel.setdefault("assets", [])
for tok in sys.argv[2:]:
    if tok.startswith("--"):
        break
    p = Path(tok)
    if p.is_file():
        digest = "sha256:" + hashlib.sha256(p.read_bytes()).hexdigest()
        assets = [a for a in assets if a.get("name") != p.name]
        assets.append({"name": p.name, "digest": digest})
rel["assets"] = assets
state.write_text(json.dumps(rel), encoding="utf-8")
PY
  exit 0
fi
exit 1
EOF
chmod +x "$MOCK_DIR/bin/m5-gh"

: >"$M5_BIN_LOG"
rm -f "$M5_BIN_EV"
expect_exit 0 "promote delegates binary-only github-release to delivery-binary-release.sh" \
  bash "$PROMOTE" --unit mcpx --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" --repo-dir "$REPO" \
  --units-json "$UNITS_JSON_REAL" \
  --dest-class github-release --artifact-type release-asset --verify-kind asset-sha \
  --artifact "$ART" --sha256-file "$ART_SHA_FILE" --artifact-digest "$ART_DIGEST" --evidence "$EV_BIN" \
  --fleet-bin "$MOCK_DIR/bin/m5-bin-fleet" --gh-bin "$MOCK_DIR/bin/m5-gh" \
  --out-json "$TMP/res-m5-bin.json"
python3 - <<'PY' "$M5_BIN_LOG" "$M5_BIN_EV" "$TMP/res-m5-bin.json" "$ART_DIGEST"
import json, sys
lines = open(sys.argv[1]).read().splitlines()
fleet_idx = next(i for i, l in enumerate(lines) if l.startswith("fleet release "))
upload_idx = next(i for i, l in enumerate(lines) if l.startswith("gh release upload "))
assert fleet_idx < upload_idx, lines
ev = json.load(open(sys.argv[2]))
assert ev["destination"]["class"] == "release-asset", ev
assert ev["live_verify"] is None, ev
res = json.load(open(sys.argv[3]))
assert res["adapter"] == "delivery-binary-release.sh", res
assert res["install_performed"] is False, res
assert res["upload_action"] == "uploaded", res
assert res["asset_api_digest"] == sys.argv[4], res
assert res["tag"] == "mcpx/v0.3.0", res
assert res["live_verify"]["ok"] is True and res["live_verify"]["install_performed"] is False, res
PY

# Tampered .sha256 sidecar must be refused exit 3 before calling fleet or gh.
BAD_SIDECAR="$TMP/bad-unit-a.sha256"
printf '%s  unit-a.bin\n' "$BAD_SHA" >"$BAD_SIDECAR"
: >"$M5_BIN_LOG"
expect_exit 3 "promote binary-only refuses tampered sidecar (exit 3)" \
  bash "$PROMOTE" --unit mcpx --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" --repo-dir "$REPO" \
  --units-json "$UNITS_JSON_REAL" \
  --dest-class github-release --artifact-type release-asset --verify-kind asset-sha \
  --artifact "$ART" --sha256-file "$BAD_SIDECAR" --artifact-digest "$ART_DIGEST" --evidence "$EV_BIN" \
  --fleet-bin "$MOCK_DIR/bin/m5-bin-fleet" --gh-bin "$MOCK_DIR/bin/m5-gh"
[[ ! -s $M5_BIN_LOG ]] || fail "fleet/gh must NOT run on tampered sidecar!"

# Propagated fleet exit codes 4 and 5 must stay intact through delegation.
expect_exit 4 "promote binary-only propagates exit 4" \
  env MOCK_M5_BIN_FLEET_EXIT=4 \
  bash "$PROMOTE" --unit mcpx --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" --repo-dir "$REPO" \
  --units-json "$UNITS_JSON_REAL" \
  --dest-class github-release --artifact-type release-asset --verify-kind asset-sha \
  --artifact "$ART" --sha256-file "$ART_SHA_FILE" --artifact-digest "$ART_DIGEST" --evidence "$EV_BIN" \
  --fleet-bin "$MOCK_DIR/bin/m5-bin-fleet" --gh-bin "$MOCK_DIR/bin/m5-gh" --no-github
expect_exit 5 "promote binary-only propagates exit 5" \
  env MOCK_M5_BIN_FLEET_EXIT=5 \
  bash "$PROMOTE" --unit mcpx --sha "$SHA_B" --environment production \
  --source-ref main --main-head-sha "$SHA_B" --repo-dir "$REPO" \
  --units-json "$UNITS_JSON_REAL" \
  --dest-class github-release --artifact-type release-asset --verify-kind asset-sha \
  --artifact "$ART" --sha256-file "$ART_SHA_FILE" --artifact-digest "$ART_DIGEST" --evidence "$EV_BIN" \
  --fleet-bin "$MOCK_DIR/bin/m5-bin-fleet" --gh-bin "$MOCK_DIR/bin/m5-gh" --no-github
pass "delivery-promote-unit delegates binary-only github-release (digest verified, no install, exit codes 3/4/5)"


# =========================================================================
# 4. delivery-timing-report.py tests
# =========================================================================

expect_exit 2 "timing rejects unknown flag" python3 "$TIMING" --unknown
expect_exit 2 "timing rejects bad sha" \
  python3 "$TIMING" --run-id 1 --batch-id b1 --batch-sha bad --out-json "$TMP/t.json"

cat >"$TMP/jobs.json" <<'JSON'
{
  "jobs": [
    {"id": 1, "name": "gate: resolve batch", "runner_id": 10, "conclusion": "success", "created_at": "2026-12-19T12:00:00Z", "started_at": "2026-12-19T12:00:20Z", "completed_at": "2026-12-19T12:00:35Z"},
    {"id": 2, "name": "build: unit-a", "runner_id": 11, "conclusion": "success", "created_at": "2026-12-19T12:00:35Z", "started_at": "2026-12-19T12:00:45Z", "completed_at": "2026-12-19T12:02:45Z"},
    {"id": 3, "name": "weird-unclassified-job", "runner_id": 12, "conclusion": "success", "created_at": "2026-12-19T12:02:45Z", "started_at": "2026-12-19T12:02:45Z", "completed_at": "2026-12-19T12:02:55Z"},
    {"id": 4, "name": "promote: skipped-unit", "runner_id": null, "conclusion": "skipped", "created_at": "2026-12-19T12:02:55Z", "started_at": "2026-12-19T12:02:55Z", "completed_at": "2026-12-19T12:02:55Z"}
  ]
}
JSON
mkdir -p "$TMP/uresults"
cp "$TMP/res-a.json" "$TMP/uresults/unit-a.json"

expect_exit 0 "timing report generates separated buckets" \
  python3 "$TIMING" --run-id 42 --run-attempt 1 --batch-id b1 --batch-sha "$SHA_B" \
  --event-timestamp "2026-12-19T12:00:00Z" --gate-started-at "2026-12-19T12:02:00Z" \
  --jobs-json "$TMP/jobs.json" --unit-results-dir "$TMP/uresults" \
  --out-json "$TMP/timings.json" --out-manifest "$TMP/manifest.json" \
  --step-summary "$TMP/summary.md" --sla-seconds 900
python3 - <<'PY' "$TMP/timings.json" "$TMP/summary.md"
import json, sys
d = json.load(open(sys.argv[1]))
assert d["schema"] == "fleet-delivery-timings/v1", d
assert d["timings"]["queue_delay_s"] == 120, d
assert d["timings"]["runner_queue_s"] == 30, d
assert d["timings"]["gate_s"] == 15, d
assert d["timings"]["build_s"] == 120, d
assert d["timings"]["sla_15min_met"] is True, d
assert d["unclassified_jobs"] == ["weird-unclassified-job"], d
md = open(sys.argv[2]).read()
assert "unit-a" in md and "Queue delay" in md and "weird-unclassified-job" in md, md
assert "binary:production" in md, md
PY
pass "delivery-timing-report separates queue/build/test/deploy/verify & flags unclassified jobs"

# =========================================================================
# 5. Static workflow contract checks
# =========================================================================

python3 - <<'PY' "$WF"
import re, sys
from pathlib import Path

text = Path(sys.argv[1]).read_text(encoding="utf-8")

# Oracle: all external actions must be 40-hex SHA-pinned (ci-policy.md Action pinning).
for m in re.finditer(r"uses:\s*([^\s#]+)", text):
    ref = m.group(1)
    if ref.startswith("./"):
        continue
    assert re.match(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+@[0-9a-f]{40}$", ref), f"unpinned action: {ref}"

# Oracle: top-level permissions block must be strictly read-only.
m = re.search(r"^permissions:\n((?:  .*\n)+)", text, re.MULTILINE)
assert m, "missing top-level permissions block"
perms = m.group(1)
assert "write" not in perms, f"top-level permissions must be read-only:\n{perms}"
assert "contents: read" in perms and "actions: read" in perms, perms

# Oracle: never use cancel-in-progress: true in fleet-delivery.yml.
assert "cancel-in-progress: true" not in text, "fleet-delivery.yml must not cancel overlapping batches"

# Oracle: required triggers present.
for trig in ("push:", "schedule:", "workflow_call:", "workflow_dispatch:"):
    assert f"\n  {trig}" in text, f"missing trigger {trig}"

# Oracle: fail-fast: false on matrices so one failure never cancels unrelated units.
assert text.count("fail-fast: false") >= 2, "matrices must set fail-fast: false"

# Oracle: M1/M2 CLI alignment invariants.
assert "release records --format json" in text, "must invoke M2 release records with --format json"
assert "--format deploy-records/v1" not in text, "must not pass removed --format deploy-records/v1 flag"
assert "${WINDOW_MIN:-15}" in text, "timing-summary must guard empty WINDOW_MIN"
assert '"schema": "fleet-release-evidence/v1"' in text, "build-test must emit fleet-release-evidence/v1"

# Oracle: valid YAML if PyYAML is installed.
try:
    import yaml
    doc = yaml.safe_load(text)
    assert isinstance(doc, dict) and "jobs" in doc
except ImportError:
    pass
PY
pass "fleet-delivery.yml static contract (read-only perms, SHA pins, triggers, non-cancel, fail-fast: false, M1/M2 alignment)"

printf '\nALL %d delivery script & workflow contract tests passed!\n' "$PASS"
