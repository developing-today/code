#!/usr/bin/env bash
# delivery-promote-unit.sh — Safe, idempotent, independently verified unit promotion.
#
# Command-line contract (#3352):
#   Declares all options below and parses strictly before any git, network,
#   fleet, curl, or file write operation. Unknown flags, duplicate flags, stray
#   positionals, missing/empty values, or malformed SHAs/digests exit 2.
#
# Safety invariants:
#   1. Production guard: promoting to production requires source_ref on main
#      AND resolved sha == origin/main head (refused exit 3 otherwise).
#   2. Dependency isolation: if --plan is given, refuses when unit is blocked
#      or any unit in `requires` failed/is missing in --build-results-dir.
#   3. Evidence completeness & freshness: refuses when evidence unit/sha/digest
#      mismatches or any check is not `success` (exit 3).
#   4. Artifact reuse: computes SHA-256 of the exact prebuilt artifact and
#      refuses on mismatch (exit 3); never rebuilds between test and promote.
#   5. Ancestry guard: refuses when --last-deployed-sha is not an ancestor of
#      --sha (older/diverged run never overwrites a newer deployment, exit 3).
#   6. Idempotency & bounded retry: key=(unit, sha, artifact_digest, env).
#      Retries ONLY retryable Fleet exit code 4; never retries refusal exit 3.
#   7. Live verification: verifies live HTTP version/health (or --verify-cmd);
#      if verify fails, writes outcome="verify-failed" + fix-forward guidance
#      and exits 1 (never marks unit successful or re-tags a failed version).
#
# Exit codes:
#   0  promoted (or idempotent noop / dry-run succeeded) and live verify passed
#   1  live verification failed, deploy/upload failed, or unexpected error
#   2  usage / argument error
#   3  fail-closed refusal (guard/digest/evidence/ancestry/dependency/conflict)
#   4  retryable conflict propagated from Fleet / M5 adapter
#   5  backend error propagated from Fleet / M5 adapter
set -euo pipefail

usage() {
  cat >&2 <<'EOF'
usage: delivery-promote-unit.sh --unit ID --sha 40HEX --environment ENV --artifact PATH --artifact-digest sha256:64HEX --evidence PATH [OPTIONS]
EOF
}

fail_usage() {
  printf 'delivery-promote-unit: usage error: %s\n' "$1" >&2
  usage
  exit 2
}

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

UNIT=""
SHA=""
ENVIRONMENT=""
ARTIFACT=""
ARTIFACT_DIGEST=""
EVIDENCE=""
PLAN_JSON=""
BUILD_RESULTS_DIR=""
LAST_DEPLOYED_SHA=""
MAIN_HEAD_SHA=""
SOURCE_REF="main"
REPO_DIR="."
REMOTE="origin"
FLEET_BIN="fleet"
FLEET_VERSION="unknown"
FLEET_SHA256=""
REPO="developing-today/code"
KIND="binary"
DEST_CLASS=""
CHANNEL=""
CHANGE_CLASS="fix"
ARTIFACT_TYPE=""
VERIFY_KIND=""
BATCH_ID=""
RUN_ID=""
RUN_ATTEMPT="1"
RUN_URL=""
ACTOR="github-actions[bot]"
VERIFY_URL=""
VERIFY_EXPECT=""
VERIFY_CMD=""
VERIFY_ATTEMPTS=""
VERIFY_DELAY_SECONDS=""
MAX_ATTEMPTS="3"
RETRY_BASE_SECONDS="5"
OUT_JSON=""
GITHUB_OUTPUT_FILE=""
STEP_SUMMARY_FILE=""
IDEMPOTENCY_STATE=""
GH_BIN="gh"
CURL_BIN="curl"
GIT_BIN="git"
SHA256_BIN="sha256sum"
WRANGLER_BIN=""
UNITS_JSON=""
SHA256_FILE=""
ASSET_NAME=""
DEPLOY_CMD=""
CF_RELEASE_SCRIPT=""
WORKER_RELEASE_SCRIPT="${SCRIPT_DIR}/delivery-worker-release.sh"
BINARY_RELEASE_SCRIPT="${SCRIPT_DIR}/delivery-binary-release.sh"
BUILD_S="0"
TEST_S="0"
NOW_ISO=""
DRY_RUN=0
CREATE_DEPLOYMENT=0
FIX_FORWARD=1
LEGACY_PROMOTE=0
NO_GITHUB=0
NO_LATEST=0

declare -A SEEN_OPT=()

require_val() {
  local opt="$1"
  local val="${2-}"
  local has_next="$3"
  if [[ -n ${SEEN_OPT[$opt]:-} ]]; then
    fail_usage "duplicate option: $opt"
  fi
  SEEN_OPT["$opt"]=1
  if [[ $has_next -ne 1 || -z $val ]]; then
    fail_usage "$opt requires a non-empty value"
  fi
}

while [[ $# -gt 0 ]]; do
  arg="$1"
  case "$arg" in
  --dry-run)
    [[ -z ${SEEN_OPT[--dry - run]:-} ]] || fail_usage "duplicate option: --dry-run"
    SEEN_OPT[--dry - run]=1
    DRY_RUN=1
    shift
    ;;
  --create-deployment)
    [[ -z ${SEEN_OPT[--create - deployment]:-} ]] || fail_usage "duplicate option: --create-deployment"
    SEEN_OPT[--create - deployment]=1
    CREATE_DEPLOYMENT=1
    shift
    ;;
  --fix-forward-on-verify-fail)
    [[ -z ${SEEN_OPT[--fix - forward - on - verify - fail]:-} ]] || fail_usage "duplicate option: --fix-forward-on-verify-fail"
    SEEN_OPT[--fix - forward - on - verify - fail]=1
    FIX_FORWARD=1
    shift
    ;;
  --legacy-promote)
    [[ -z ${SEEN_OPT[--legacy - promote]:-} ]] || fail_usage "duplicate option: --legacy-promote"
    SEEN_OPT[--legacy - promote]=1
    LEGACY_PROMOTE=1
    shift
    ;;
  --no-github)
    [[ -z ${SEEN_OPT[--no - github]:-} ]] || fail_usage "duplicate option: --no-github"
    SEEN_OPT[--no - github]=1
    NO_GITHUB=1
    shift
    ;;
  --no-latest)
    [[ -z ${SEEN_OPT[--no - latest]:-} ]] || fail_usage "duplicate option: --no-latest"
    SEEN_OPT[--no - latest]=1
    NO_LATEST=1
    shift
    ;;
  --unit)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    UNIT="$2"
    shift 2
    ;;
  --sha)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    SHA="$2"
    shift 2
    ;;
  --environment)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    ENVIRONMENT="$2"
    shift 2
    ;;
  --artifact)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    ARTIFACT="$2"
    shift 2
    ;;
  --artifact-digest)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    ARTIFACT_DIGEST="$2"
    shift 2
    ;;
  --evidence)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    EVIDENCE="$2"
    shift 2
    ;;
  --plan)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    PLAN_JSON="$2"
    shift 2
    ;;
  --build-results-dir)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    BUILD_RESULTS_DIR="$2"
    shift 2
    ;;
  --last-deployed-sha)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    LAST_DEPLOYED_SHA="$2"
    shift 2
    ;;
  --main-head-sha)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    MAIN_HEAD_SHA="$2"
    shift 2
    ;;
  --source-ref)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    SOURCE_REF="$2"
    shift 2
    ;;
  --repo-dir)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    REPO_DIR="$2"
    shift 2
    ;;
  --remote)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    REMOTE="$2"
    shift 2
    ;;
  --fleet-bin)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    FLEET_BIN="$2"
    shift 2
    ;;
  --fleet-version)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    FLEET_VERSION="$2"
    shift 2
    ;;
  --fleet-sha256)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    FLEET_SHA256="$2"
    shift 2
    ;;
  --repo)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    REPO="$2"
    shift 2
    ;;
  --kind)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    KIND="$2"
    shift 2
    ;;
  --dest-class)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    DEST_CLASS="$2"
    shift 2
    ;;
  --channel)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    CHANNEL="$2"
    shift 2
    ;;
  --change-class)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    CHANGE_CLASS="$2"
    shift 2
    ;;
  --artifact-type)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    ARTIFACT_TYPE="$2"
    shift 2
    ;;
  --verify-kind)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    VERIFY_KIND="$2"
    shift 2
    ;;
  --batch-id)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    BATCH_ID="$2"
    shift 2
    ;;
  --run-id)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    RUN_ID="$2"
    shift 2
    ;;
  --run-attempt)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    RUN_ATTEMPT="$2"
    shift 2
    ;;
  --run-url)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    RUN_URL="$2"
    shift 2
    ;;
  --actor)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    ACTOR="$2"
    shift 2
    ;;
  --verify-url)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    VERIFY_URL="$2"
    shift 2
    ;;
  --verify-expect)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    VERIFY_EXPECT="$2"
    shift 2
    ;;
  --verify-cmd)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    VERIFY_CMD="$2"
    shift 2
    ;;
  --verify-attempts)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    VERIFY_ATTEMPTS="$2"
    shift 2
    ;;
  --verify-delay-seconds)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    VERIFY_DELAY_SECONDS="$2"
    shift 2
    ;;
  --max-attempts)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    MAX_ATTEMPTS="$2"
    shift 2
    ;;
  --retry-base-seconds)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    RETRY_BASE_SECONDS="$2"
    shift 2
    ;;
  --out-json)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    OUT_JSON="$2"
    shift 2
    ;;
  --github-output)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    GITHUB_OUTPUT_FILE="$2"
    shift 2
    ;;
  --step-summary)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    STEP_SUMMARY_FILE="$2"
    shift 2
    ;;
  --idempotency-state)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    IDEMPOTENCY_STATE="$2"
    shift 2
    ;;
  --gh-bin)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    GH_BIN="$2"
    shift 2
    ;;
  --curl-bin)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    CURL_BIN="$2"
    shift 2
    ;;
  --git-bin)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    GIT_BIN="$2"
    shift 2
    ;;
  --sha256-bin)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    SHA256_BIN="$2"
    shift 2
    ;;
  --wrangler-bin)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    WRANGLER_BIN="$2"
    shift 2
    ;;
  --units-json)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    UNITS_JSON="$2"
    shift 2
    ;;
  --sha256-file)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    SHA256_FILE="$2"
    shift 2
    ;;
  --asset-name)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    ASSET_NAME="$2"
    shift 2
    ;;
  --deploy-cmd)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    DEPLOY_CMD="$2"
    shift 2
    ;;
  --cf-release-script)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    CF_RELEASE_SCRIPT="$2"
    shift 2
    ;;
  --worker-release-script)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    WORKER_RELEASE_SCRIPT="$2"
    shift 2
    ;;
  --binary-release-script)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    BINARY_RELEASE_SCRIPT="$2"
    shift 2
    ;;
  --build-s)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    BUILD_S="$2"
    shift 2
    ;;
  --test-s)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    TEST_S="$2"
    shift 2
    ;;
  --now)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    NOW_ISO="$2"
    shift 2
    ;;
  --*=*) fail_usage "use '--option value' form (got $arg)" ;;
  *) fail_usage "unexpected argument: $arg" ;;
  esac
done

# Validate required arguments strictly before any side effect.
[[ -n $UNIT ]] || fail_usage "--unit is required"
[[ $UNIT =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]] || fail_usage "invalid --unit: $UNIT"

[[ -n $SHA ]] || fail_usage "--sha is required"
SHA="${SHA,,}"
[[ $SHA =~ ^[0-9a-f]{40}$ ]] || fail_usage "--sha must be 40-hex (got $SHA)"

case "$ENVIRONMENT" in
production | staging | prerelease) ;;
"") fail_usage "--environment is required" ;;
*) fail_usage "invalid --environment: $ENVIRONMENT" ;;
esac

case "$CHANGE_CLASS" in
feature | fix) ;;
*) fail_usage "--change-class must be feature|fix (got $CHANGE_CLASS)" ;;
esac

[[ -n $ARTIFACT ]] || fail_usage "--artifact is required"
[[ -n $ARTIFACT_DIGEST ]] || fail_usage "--artifact-digest is required"
ARTIFACT_DIGEST="${ARTIFACT_DIGEST,,}"
if [[ $ARTIFACT_DIGEST =~ ^[0-9a-f]{64}$ ]]; then
  ARTIFACT_DIGEST="sha256:${ARTIFACT_DIGEST}"
fi
[[ $ARTIFACT_DIGEST =~ ^sha256:[0-9a-f]{64}$ ]] || fail_usage "--artifact-digest must be sha256:<64-hex> (got $ARTIFACT_DIGEST)"

[[ -n $EVIDENCE ]] || fail_usage "--evidence is required"

if [[ -n $LAST_DEPLOYED_SHA ]]; then
  LAST_DEPLOYED_SHA="${LAST_DEPLOYED_SHA,,}"
  [[ $LAST_DEPLOYED_SHA =~ ^[0-9a-f]{40}$ ]] || fail_usage "--last-deployed-sha must be 40-hex"
fi
if [[ -n $MAIN_HEAD_SHA ]]; then
  MAIN_HEAD_SHA="${MAIN_HEAD_SHA,,}"
  [[ $MAIN_HEAD_SHA =~ ^[0-9a-f]{40}$ ]] || fail_usage "--main-head-sha must be 40-hex"
fi
if [[ -n $FLEET_SHA256 ]]; then
  FLEET_SHA256="${FLEET_SHA256,,}"
  [[ $FLEET_SHA256 =~ ^[0-9a-f]{64}$ ]] || fail_usage "--fleet-sha256 must be 64-hex"
fi
if ! [[ $MAX_ATTEMPTS =~ ^[0-9]{1,2}$ ]] || ((10#$MAX_ATTEMPTS < 1 || 10#$MAX_ATTEMPTS > 10)); then
  fail_usage "--max-attempts must be 1..10"
fi
MAX_ATTEMPTS="$((10#$MAX_ATTEMPTS))"
if ! [[ $RETRY_BASE_SECONDS =~ ^[0-9]{1,3}$ ]]; then
  fail_usage "--retry-base-seconds must be 0..999"
fi
RETRY_BASE_SECONDS="$((10#$RETRY_BASE_SECONDS))"
if [[ -n $VERIFY_ATTEMPTS ]] && { ! [[ $VERIFY_ATTEMPTS =~ ^[1-9][0-9]{0,2}$ ]] || ((10#$VERIFY_ATTEMPTS > 100)); }; then
  fail_usage "--verify-attempts must be 1..100"
fi
if [[ -n $VERIFY_DELAY_SECONDS ]] && { ! [[ $VERIFY_DELAY_SECONDS =~ ^[0-9]{1,2}$ ]] || ((10#$VERIFY_DELAY_SECONDS > 60)); }; then
  fail_usage "--verify-delay-seconds must be 0..60"
fi
if ! [[ $BUILD_S =~ ^[0-9]+$ ]] || ! [[ $TEST_S =~ ^[0-9]+$ ]]; then
  fail_usage "--build-s and --test-s must be non-negative integers"
fi

if [[ -z $NOW_ISO ]]; then
  NOW_ISO="$(date -u '+%Y-%m-%dT%H:%M:%SZ')"
fi

IDEMPOTENCY_KEY="$(printf '%s|%s|%s|%s' "$UNIT" "$SHA" "$ARTIFACT_DIGEST" "$ENVIRONMENT" | "$SHA256_BIN" | awk '{print $1}')"
DEPLOY_S=0
VERIFY_S=0
RELEASE_TAG=""
REPO_TAG=""
RELEASE_URL=""
LEDGER_REF=""
NOOP="false"
CHECKS_JSON="[]"
INPUT_HASH=""
LIVE_VERIFY_JSON="null"
FIX_FORWARD_NOTE=""
ADAPTER_NAME=""
INSTALL_PERFORMED=""
UPLOAD_ACTION=""
ASSET_API_DIGEST=""
WORKER_VERSION_ID=""
TMP_CLEANUP_DIR=""

cleanup_tmp() {
  if [[ -n $TMP_CLEANUP_DIR && -d $TMP_CLEANUP_DIR ]]; then
    rm -rf "$TMP_CLEANUP_DIR"
  fi
}
trap cleanup_tmp EXIT

write_result() {
  local outcome="$1"
  local refusal_reason="$2"
  local exit_code="$3"

  local doc
  doc="$(
    UNIT="$UNIT" SHA="$SHA" INPUT_HASH="$INPUT_HASH" ARTIFACT_DIGEST="$ARTIFACT_DIGEST" \
      KIND="$KIND" DEST_CLASS="$DEST_CLASS" CHANNEL="$CHANNEL" ARTIFACT_TYPE="$ARTIFACT_TYPE" \
      RELEASE_TAG="$RELEASE_TAG" REPO_TAG="$REPO_TAG" \
      CHECKS_JSON="$CHECKS_JSON" OUTCOME="$outcome" ENVIRONMENT="$ENVIRONMENT" \
      RELEASE_URL="$RELEASE_URL" LEDGER_REF="$LEDGER_REF" LIVE_VERIFY_JSON="$LIVE_VERIFY_JSON" \
      BUILD_S="$BUILD_S" TEST_S="$TEST_S" DEPLOY_S="$DEPLOY_S" VERIFY_S="$VERIFY_S" \
      ACTOR="$ACTOR" FLEET_VERSION="$FLEET_VERSION" FLEET_SHA256="$FLEET_SHA256" \
      NOW_ISO="$NOW_ISO" BATCH_ID="$BATCH_ID" RUN_ID="$RUN_ID" RUN_ATTEMPT="$RUN_ATTEMPT" \
      RUN_URL="$RUN_URL" IDEMPOTENCY_KEY="$IDEMPOTENCY_KEY" NOOP="$NOOP" \
      REFUSAL_REASON="$refusal_reason" FIX_FORWARD_NOTE="$FIX_FORWARD_NOTE" \
      ADAPTER_NAME="$ADAPTER_NAME" INSTALL_PERFORMED="$INSTALL_PERFORMED" \
      UPLOAD_ACTION="$UPLOAD_ACTION" ASSET_API_DIGEST="$ASSET_API_DIGEST" \
      WORKER_VERSION_ID="$WORKER_VERSION_ID" \
      python3 - <<'PY'
import json, os

def load_or(raw, default):
    try:
        return json.loads(raw)
    except Exception:
        return default

run_id_raw = os.environ["RUN_ID"].strip()
run_obj = (
    {
        "id": int(run_id_raw),
        "attempt": int(os.environ["RUN_ATTEMPT"] or "1"),
        "url": os.environ["RUN_URL"] or None,
    }
    if run_id_raw.isdigit()
    else None
)
dest_class = os.environ["DEST_CLASS"] or os.environ["KIND"]
artifact_kind = os.environ["ARTIFACT_TYPE"] or os.environ["KIND"]
input_hash = os.environ["INPUT_HASH"].strip()
if input_hash and not input_hash.startswith("sha256:"):
    input_hash = f"sha256:{input_hash}"

rec = {
    "schema": "fleet-release-evidence/v1",
    "unit": os.environ["UNIT"],
    "sha": os.environ["SHA"],
    "input_hash": input_hash or None,
    "artifact_digest": os.environ["ARTIFACT_DIGEST"],
    "artifact_kind": artifact_kind,
    "version": os.environ["RELEASE_TAG"] or None,
    "tag": os.environ["RELEASE_TAG"] or None,
    "repo_tag": os.environ["REPO_TAG"],
    "checks": load_or(os.environ["CHECKS_JSON"], []),
    "outcome": os.environ["OUTCOME"],
    "noop": os.environ["NOOP"] == "true",
    "idempotency_key": os.environ["IDEMPOTENCY_KEY"],
    "destination": {
        "class": dest_class,
        "env": os.environ["ENVIRONMENT"],
        "channel": os.environ["CHANNEL"] or None,
        "ref": os.environ["RELEASE_URL"],
    },
    "evidence_ledger_ref": os.environ["LEDGER_REF"],
    "live_verify": load_or(os.environ["LIVE_VERIFY_JSON"], None),
    "timings": {
        "queue_s": 0,
        "build_s": int(os.environ["BUILD_S"]),
        "test_s": int(os.environ["TEST_S"]),
        "deploy_s": int(os.environ["DEPLOY_S"]),
        "verify_s": int(os.environ["VERIFY_S"]),
    },
    "actor": os.environ["ACTOR"],
    "tool": f"fleet:{os.environ['FLEET_VERSION']}" + (f" ({os.environ['FLEET_SHA256'][:12]})" if os.environ["FLEET_SHA256"] else ""),
    "at": os.environ["NOW_ISO"],
    "batch": os.environ["BATCH_ID"] or None,
    "run": run_obj,
    "refusal_reason": os.environ["REFUSAL_REASON"],
    "fix_forward": os.environ["FIX_FORWARD_NOTE"],
}
if os.environ["ADAPTER_NAME"]:
    rec["adapter"] = os.environ["ADAPTER_NAME"]
if os.environ["INSTALL_PERFORMED"] == "false":
    rec["install_performed"] = False
elif os.environ["INSTALL_PERFORMED"] == "true":
    rec["install_performed"] = True
if os.environ["UPLOAD_ACTION"]:
    rec["upload_action"] = os.environ["UPLOAD_ACTION"]
if os.environ["ASSET_API_DIGEST"]:
    rec["asset_api_digest"] = os.environ["ASSET_API_DIGEST"]
if os.environ["WORKER_VERSION_ID"]:
    rec["version_id"] = os.environ["WORKER_VERSION_ID"]
print(json.dumps(rec, indent=2, sort_keys=True))
PY
  )"

  if [[ -n $OUT_JSON ]]; then
    mkdir -p "$(dirname "$OUT_JSON")"
    printf '%s\n' "$doc" >"$OUT_JSON"
  fi
  if [[ -n $GITHUB_OUTPUT_FILE ]]; then
    mkdir -p "$(dirname "$GITHUB_OUTPUT_FILE")"
    {
      printf 'outcome=%s\n' "$outcome"
      printf 'tag=%s\n' "$RELEASE_TAG"
      printf 'noop=%s\n' "$NOOP"
      printf 'idempotency_key=%s\n' "$IDEMPOTENCY_KEY"
      printf 'release_url=%s\n' "$RELEASE_URL"
    } >>"$GITHUB_OUTPUT_FILE"
  fi
  if [[ -n $STEP_SUMMARY_FILE ]]; then
    mkdir -p "$(dirname "$STEP_SUMMARY_FILE")"
    {
      printf '#### Unit `%s` → `%s`: `%s`\n' "$UNIT" "$ENVIRONMENT" "$outcome"
      printf '- SHA: `%s`\n' "$SHA"
      printf '- Artifact digest: `%s`\n' "$ARTIFACT_DIGEST"
      if [[ -n $RELEASE_TAG ]]; then printf '- Tag: `%s` (noop=`%s`)\n' "$RELEASE_TAG" "$NOOP"; fi
      if [[ -n $refusal_reason ]]; then printf '- Reason: %s\n' "$refusal_reason"; fi
      if [[ -n $FIX_FORWARD_NOTE ]]; then printf '- Recovery: %s\n' "$FIX_FORWARD_NOTE"; fi
      printf '\n'
    } >>"$STEP_SUMMARY_FILE"
  fi
  if [[ -n $refusal_reason ]]; then
    printf 'delivery-promote-unit: %s: %s\n' "$outcome" "$refusal_reason" >&2
  fi
  printf '%s\n' "$doc"
  exit "$exit_code"
}

# --- Guard 1: Production main-only guard ---
if [[ $ENVIRONMENT == "production" ]]; then
  if [[ $SOURCE_REF != "main" && $SOURCE_REF != "refs/heads/main" ]]; then
    write_result "refused" "production-ref-guard: source_ref=$SOURCE_REF is not main" 3
  fi
  if [[ -z $MAIN_HEAD_SHA ]]; then
    write_result "refused" "production-ref-guard: --main-head-sha is required for production promote" 3
  fi
  if [[ $SHA != "$MAIN_HEAD_SHA" ]]; then
    write_result "refused" "production-ref-guard: sha=$SHA does not match origin/main head=$MAIN_HEAD_SHA" 3
  fi
fi

# --- Guard 2: Plan dependency & blocked_by isolation ---
if [[ -n $PLAN_JSON ]]; then
  [[ -f $PLAN_JSON ]] || write_result "refused" "missing plan file: $PLAN_JSON" 3
  dep_check="$(
    UNIT="$UNIT" SHA="$SHA" PLAN_JSON="$PLAN_JSON" BUILD_RESULTS_DIR="$BUILD_RESULTS_DIR" \
      python3 - <<'PY'
import json, os, sys
from pathlib import Path
plan = json.loads(Path(os.environ["PLAN_JSON"]).read_text(encoding="utf-8"))
unit_id = os.environ["UNIT"]
sha = os.environ["SHA"]
entries = [u for u in plan.get("units", []) if isinstance(u, dict) and u.get("id") == unit_id]
if not entries:
    print(f"unit {unit_id} not found in plan")
    sys.exit(3)
u = entries[0]
blocked_by = u.get("blocked_by") or []
if u.get("status") == "blocked" or blocked_by:
    print(f"unit {unit_id} blocked_by {','.join(map(str, blocked_by)) or 'plan-status'}")
    sys.exit(3)
bdir = os.environ.get("BUILD_RESULTS_DIR", "")
requires = u.get("requires") or []
if bdir and requires:
    for dep in requires:
        p = Path(bdir) / f"{dep}.json"
        if not p.is_file():
            print(f"dependency {dep} missing build/test result")
            sys.exit(3)
        try:
            d = json.loads(p.read_text(encoding="utf-8"))
        except Exception:
            print(f"dependency {dep} unreadable build/test result")
            sys.exit(3)
        if d.get("status") != "pass":
            print(f"dependency {dep} failed (status={d.get('status')})")
            sys.exit(3)
        if str(d.get("sha", "")).lower() != sha:
            print(f"dependency {dep} result is stale (sha={d.get('sha')} != {sha})")
            sys.exit(3)
print("OK")
PY
  )" || write_result "blocked" "dependency-gate: $dep_check" 3
fi

# --- Guard 3: Evidence completeness & freshness ---
[[ -f $EVIDENCE ]] || write_result "refused" "missing evidence file: $EVIDENCE" 3
ev_check="$(
  UNIT="$UNIT" SHA="$SHA" ARTIFACT_DIGEST="$ARTIFACT_DIGEST" EVIDENCE="$EVIDENCE" \
    python3 - <<'PY'
import json, os, sys
from pathlib import Path
try:
    ev = json.loads(Path(os.environ["EVIDENCE"]).read_text(encoding="utf-8"))
except Exception as exc:
    print(f"unreadable evidence JSON: {exc}")
    sys.exit(3)
if not isinstance(ev, dict):
    print("evidence must be a JSON object")
    sys.exit(3)
unit = os.environ["UNIT"]
sha = os.environ["SHA"]
want_digest = os.environ["ARTIFACT_DIGEST"]
if ev.get("unit") != unit:
    print(f"evidence unit mismatch: got {ev.get('unit')!r}, expected {unit!r}")
    sys.exit(3)
if str(ev.get("sha", "")).lower() != sha:
    print(f"stale evidence sha: got {ev.get('sha')!r}, expected {sha!r}")
    sys.exit(3)
ev_digest = str(ev.get("artifact_digest", "")).lower()
if ev_digest and not ev_digest.startswith("sha256:"):
    ev_digest = f"sha256:{ev_digest}"
if ev_digest != want_digest:
    print(f"evidence artifact_digest mismatch: got {ev_digest!r}, expected {want_digest!r}")
    sys.exit(3)
ev_status = ev.get("status")
ev_outcome = ev.get("outcome")
if ev_status is not None:
    if ev_status != "pass":
        print(f"evidence status is not pass (got {ev_status!r})")
        sys.exit(3)
elif ev.get("schema") == "fleet-release-evidence/v1":
    if ev_outcome != "success":
        print(f"evidence outcome is not success (got {ev_outcome!r})")
        sys.exit(3)
else:
    print(f"evidence status is not pass (got {ev_status!r})")
    sys.exit(3)
checks = ev.get("checks")
if not isinstance(checks, list) or not checks:
    print("evidence checks[] missing or empty")
    sys.exit(3)
for c in checks:
    if not isinstance(c, dict):
        print(f"evidence check is invalid: {c!r}")
        sys.exit(3)
    if c.get("required", True) and c.get("conclusion") != "success":
        print(f"evidence check did not succeed: {c!r}")
        sys.exit(3)
input_hash = ev.get("input_hash")
print(json.dumps({"input_hash": str(input_hash) if input_hash else "", "checks": checks}))
PY
)" || write_result "refused" "evidence-guard: $ev_check" 3

INPUT_HASH="$(printf '%s' "$ev_check" | python3 -c 'import json,sys; print(json.load(sys.stdin)["input_hash"])')"
CHECKS_JSON="$(printf '%s' "$ev_check" | python3 -c 'import json,sys; print(json.dumps(json.load(sys.stdin)["checks"]))')"

# --- Guard 4: Artifact digest verification (reuse exact artifact, no rebuild) ---
[[ -f $ARTIFACT ]] || write_result "refused" "artifact file not found: $ARTIFACT" 3
actual_hex="$("$SHA256_BIN" "$ARTIFACT" | awk '{print $1}')"
actual_hex="${actual_hex,,}"
if [[ "sha256:${actual_hex}" != "$ARTIFACT_DIGEST" ]]; then
  write_result "refused" "artifact-digest-mismatch: expected $ARTIFACT_DIGEST, got sha256:$actual_hex" 3
fi

# --- Guard 5: Ancestry guard (older SHA must never overwrite newer deployed SHA) ---
if [[ -n $LAST_DEPLOYED_SHA && $LAST_DEPLOYED_SHA != "$SHA" ]]; then
  if ! "$GIT_BIN" -C "$REPO_DIR" merge-base --is-ancestor "$LAST_DEPLOYED_SHA" "$SHA" 2>/dev/null; then
    write_result "refused" "ancestry-regression: candidate sha=$SHA is not a descendant of last deployed sha=$LAST_DEPLOYED_SHA" 3
  fi
fi

# --- Optional local idempotency state check ---
if [[ -n $IDEMPOTENCY_STATE && -f $IDEMPOTENCY_STATE ]]; then
  existing_json="$(
    IDEMP_KEY="$IDEMPOTENCY_KEY" STATE_FILE="$IDEMPOTENCY_STATE" \
      python3 - <<'PY'
import json, os, sys
from pathlib import Path
try:
    data = json.loads(Path(os.environ["STATE_FILE"]).read_text(encoding="utf-8"))
except Exception:
    sys.exit(1)
entry = data.get(os.environ["IDEMP_KEY"])
if isinstance(entry, dict):
    print(json.dumps(entry))
    sys.exit(0)
sys.exit(1)
PY
  )" || existing_json=""
  if [[ -n $existing_json ]]; then
    NOOP="true"
    RELEASE_TAG="$(printf '%s' "$existing_json" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("tag",""))')"
    REPO_TAG="$(printf '%s' "$existing_json" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("repo_tag",""))')"
    RELEASE_URL="$(printf '%s' "$existing_json" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("release_url",""))')"
    LEDGER_REF="$(printf '%s' "$existing_json" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("evidence_ledger_ref",""))')"
    LIVE_VERIFY_JSON='{"kind":"idempotent-noop","ok":true}'
    write_result "released" "" 0
  fi
fi

# Helper: record GitHub Deployment status (best-effort when token+flag present).
DEPLOY_ID=""
create_gh_deployment() {
  if [[ $CREATE_DEPLOYMENT -ne 1 || $DRY_RUN -eq 1 ]]; then return 0; fi
  local out
  out="$("$GH_BIN" api -X POST "repos/${REPO}/deployments" \
    -f "ref=${SHA}" \
    -f "environment=${ENVIRONMENT}" \
    -F "auto_merge=false" \
    -f "description=fleet-delivery ${UNIT} (${BATCH_ID})" \
    --jq '.id' 2>/dev/null || true)"
  if [[ $out =~ ^[0-9]+$ ]]; then
    DEPLOY_ID="$out"
    "$GH_BIN" api -X POST "repos/${REPO}/deployments/${DEPLOY_ID}/statuses" \
      -f "state=in_progress" \
      -f "log_url=${RUN_URL}" >/dev/null 2>&1 || true
  fi
}

update_gh_deployment_status() {
  local state="$1"
  local env_url="$2"
  if [[ -z $DEPLOY_ID || $DRY_RUN -eq 1 ]]; then return 0; fi
  "$GH_BIN" api -X POST "repos/${REPO}/deployments/${DEPLOY_ID}/statuses" \
    -f "state=${state}" \
    -f "environment_url=${env_url}" \
    -f "log_url=${RUN_URL}" >/dev/null 2>&1 || true
}

create_gh_deployment

# Helper: best-effort ledger attempt recording on failed promotion/verification.
record_failed_attempt() {
  local reason="$1"
  if [[ $DRY_RUN -eq 1 ]]; then return 0; fi
  local attempt_args=(
    release attempt
    --unit "$UNIT"
    --sha "$SHA"
    --outcome failed
    --repo-dir "$REPO_DIR"
    --repo "$REPO"
    --format json
    --reason "$reason"
  )
  if [[ -n $BATCH_ID ]]; then
    attempt_args+=(--batch "$BATCH_ID")
  fi
  "$FLEET_BIN" "${attempt_args[@]}" >/dev/null 2>&1 || true
}

# Helper: save local idempotency record if configured.
save_idempotency_record() {
  if [[ -n $IDEMPOTENCY_STATE && $DRY_RUN -eq 0 ]]; then
    mkdir -p "$(dirname "$IDEMPOTENCY_STATE")"
    IDEMP_KEY="$IDEMPOTENCY_KEY" STATE_FILE="$IDEMPOTENCY_STATE" \
      TAG="$RELEASE_TAG" REPO_TAG="$REPO_TAG" RELEASE_URL="$RELEASE_URL" LEDGER_REF="$LEDGER_REF" \
      python3 - <<'PY'
import json, os
from pathlib import Path
p = Path(os.environ["STATE_FILE"])
data = {}
if p.is_file():
    try:
        data = json.loads(p.read_text(encoding="utf-8"))
    except Exception:
        data = {}
data[os.environ["IDEMP_KEY"]] = {
    "tag": os.environ["TAG"],
    "repo_tag": os.environ["REPO_TAG"],
    "release_url": os.environ["RELEASE_URL"],
    "evidence_ledger_ref": os.environ["LEDGER_REF"],
}
p.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n", encoding="utf-8")
PY
  fi
}

resolve_adapter_channel() {
  if [[ -n $CHANNEL ]]; then
    case "$CHANNEL" in
    production | prerelease) printf '%s' "$CHANNEL" ;;
    staging) printf 'prerelease' ;;
    *) printf '%s' "$CHANNEL" ;;
    esac
  elif [[ $ENVIRONMENT == "production" ]]; then
    printf 'production'
  else
    printf 'prerelease'
  fi
}

resolve_adapter_ref() {
  if [[ $SOURCE_REF == "refs/heads/main" ]]; then
    printf 'main'
  else
    printf '%s' "$SOURCE_REF"
  fi
}

resolve_units_json() {
  if [[ -n $UNITS_JSON ]]; then
    printf '%s' "$UNITS_JSON"
  elif [[ -f "${REPO_DIR}/deploy/units.json" ]]; then
    printf '%s' "${REPO_DIR}/deploy/units.json"
  elif [[ -f "deploy/units.json" ]]; then
    printf '%s' "deploy/units.json"
  else
    printf '%s' "${REPO_DIR}/deploy/units.json"
  fi
}

write_adapter_checks_file() {
  local out_file="$1"
  CHECKS_JSON="$CHECKS_JSON" SHA="$SHA" RUN_ID="$RUN_ID" RUN_URL="$RUN_URL" \
    python3 - "$out_file" <<'PY'
import json, os, sys
from pathlib import Path

out_path = Path(sys.argv[1])
raw = json.loads(os.environ["CHECKS_JSON"])
run_id_raw = os.environ["RUN_ID"].strip()
default_run_id = int(run_id_raw) if run_id_raw.isdigit() else None
run_url = os.environ["RUN_URL"] or None
sha = os.environ["SHA"]
checks_out = []
for c in raw:
    if not isinstance(c, dict):
        continue
    cid = c.get("run_id")
    item = {
        "name": str(c.get("name", "")),
        "kind": c.get("kind"),
        "conclusion": str(c.get("conclusion", "")),
        "head_sha": str(c.get("head_sha") or sha),
        "required": bool(c.get("required", True)),
    }
    eff_run_id = cid if isinstance(cid, int) else default_run_id
    if eff_run_id is not None:
        item["run_id"] = eff_run_id
    eff_run_url = c.get("run_url") or run_url
    if eff_run_url:
        item["run_url"] = eff_run_url
    checks_out.append(item)
out_path.write_text(json.dumps(checks_out, indent=2) + "\n", encoding="utf-8")
PY
}

TMP_CLEANUP_DIR="$(mktemp -d)"

# --- Step 6a: Delegate cloudflare-worker to M5 delivery-worker-release.sh ---
# Enforces deploy -> live /version verify -> fleet release ordering (#28193).
if [[ $LEGACY_PROMOTE -eq 0 && $DEST_CLASS == "cloudflare-worker" && -f $WORKER_RELEASE_SCRIPT && ($VERIFY_KIND != "none" || -n $VERIFY_URL) ]]; then
  ADAPTER_NAME="delivery-worker-release.sh"
  adapter_channel="$(resolve_adapter_channel)"
  adapter_ref="$(resolve_adapter_ref)"
  adapter_units_json="$(resolve_units_json)"
  if [[ $NO_LATEST -eq 1 && $adapter_channel != "production" ]]; then
    fail_usage "--no-latest is only valid with production channel"
  fi
  adapter_checks="${TMP_CLEANUP_DIR}/worker-checks.json"
  adapter_ev="${TMP_CLEANUP_DIR}/worker-evidence.json"
  adapter_res="${TMP_CLEANUP_DIR}/worker-result.json"
  adapter_out="${TMP_CLEANUP_DIR}/worker.out"
  write_adapter_checks_file "$adapter_checks"

  w_args=(
    --unit "$UNIT"
    --sha "$SHA"
    --artifact-digest "$ARTIFACT_DIGEST"
    --channel "$adapter_channel"
    --ref "$adapter_ref"
    --env "$ENVIRONMENT"
    --class "$CHANGE_CLASS"
    --units-json "$adapter_units_json"
    --fleet-bin "$FLEET_BIN"
    --curl-bin "$CURL_BIN"
    --repo "$REPO"
    --repo-dir "$REPO_DIR"
    --remote "$REMOTE"
    --actor "$ACTOR"
    --run-attempt "$RUN_ATTEMPT"
    --checks-file "$adapter_checks"
    --evidence-out "$adapter_ev"
    --result-out "$adapter_res"
    --now "$NOW_ISO"
  )
  if [[ -n $BATCH_ID ]]; then w_args+=(--batch "$BATCH_ID"); fi
  if [[ -n $VERIFY_URL ]]; then w_args+=(--health-url "$VERIFY_URL"); fi
  if [[ -n $LAST_DEPLOYED_SHA ]]; then w_args+=(--deployed-sha "$LAST_DEPLOYED_SHA"); fi
  if [[ -n $DEPLOY_CMD ]]; then w_args+=(--deploy-cmd "$DEPLOY_CMD"); fi
  if [[ -n $CF_RELEASE_SCRIPT ]]; then w_args+=(--cf-release-script "$CF_RELEASE_SCRIPT"); fi
  if [[ -n $WRANGLER_BIN ]]; then w_args+=(--wrangler-bin "$WRANGLER_BIN"); fi
  if [[ -n $INPUT_HASH ]]; then
    w_input_hash="$INPUT_HASH"
    if [[ $w_input_hash =~ ^[0-9a-fA-F]{64}$ ]]; then
      w_input_hash="sha256:${w_input_hash,,}"
    fi
    w_args+=(--input-hash "$w_input_hash")
  fi
  if [[ $RUN_ID =~ ^[0-9]+$ ]]; then w_args+=(--run-id "$RUN_ID"); fi
  if [[ -n $RUN_URL ]]; then w_args+=(--run-url "$RUN_URL"); fi
  if [[ -n $VERIFY_ATTEMPTS ]]; then w_args+=(--verify-attempts "$VERIFY_ATTEMPTS"); fi
  if [[ -n $VERIFY_DELAY_SECONDS ]]; then w_args+=(--verify-delay-seconds "$VERIFY_DELAY_SECONDS"); fi
  if [[ $NO_GITHUB -eq 1 ]]; then w_args+=(--no-github); fi
  if [[ $NO_LATEST -eq 1 && $adapter_channel == "production" ]]; then w_args+=(--no-latest); fi
  if [[ $DRY_RUN -eq 1 ]]; then w_args+=(--dry-run); fi

  deploy_t0="$(date +%s)"
  set +e
  bash "$WORKER_RELEASE_SCRIPT" "${w_args[@]}" >"$adapter_out"
  w_rc=$?
  set -e
  deploy_t1="$(date +%s)"
  DEPLOY_S=$((deploy_t1 - deploy_t0))

  w_parse_src="$adapter_res"
  if [[ ! -s $w_parse_src ]]; then w_parse_src="$adapter_out"; fi
  w_parsed="$(
    UNIT="$UNIT" SHA="$SHA" NOW_ISO="$NOW_ISO" VERIFY_URL="$VERIFY_URL" \
      python3 - "$w_parse_src" <<'PY'
import json, os, sys
from pathlib import Path
raw = Path(sys.argv[1]).read_text(encoding="utf-8", errors="replace").strip()
try:
    d = json.loads(raw)
except Exception:
    d = {}
if not isinstance(d, dict):
    d = {}
unit = os.environ["UNIT"]
rr = d.get("release_result") if isinstance(d.get("release_result"), dict) else {}
unit_tags = rr.get("unit_tags") if isinstance(rr.get("unit_tags"), dict) else {}
pre_tags = rr.get("prerelease_tags") if isinstance(rr.get("prerelease_tags"), dict) else {}
utag = unit_tags.get(unit) or pre_tags.get(unit) or rr.get("repo_tag") or ""
release_urls = rr.get("release_urls") if isinstance(rr.get("release_urls"), dict) else {}
rurl = (
    release_urls.get(utag)
    or release_urls.get(unit)
    or (next(iter(release_urls.values()), "") if release_urls else "")
    or str(rr.get("release_url") or "")
    or str(d.get("health_url") or "")
)
status = str(d.get("status") or "")
lv = d.get("live_verify") if isinstance(d.get("live_verify"), dict) else None
if lv is None and status == "verify-failed":
    lv = {
        "kind": "http-version",
        "url": str(d.get("health_url") or os.environ["VERIFY_URL"] or ""),
        "expect": str(d.get("expected_sha") or os.environ["SHA"]),
        "observed": str(d.get("observed_sha") or "unreachable"),
        "ok": False,
        "at": os.environ["NOW_ISO"],
    }
print(json.dumps({
    "status": status,
    "code": str(d.get("code") or ""),
    "detail": str(d.get("detail") or ""),
    "guidance": str(d.get("guidance") or ""),
    "health_url": str(d.get("health_url") or ""),
    "version_id": str(d.get("version_id") or ""),
    "noop": bool(d.get("noop", rr.get("noop", False))),
    "repo_tag": str(rr.get("repo_tag") or ""),
    "unit_tag": str(utag),
    "release_url": str(rurl),
    "ledger_ref": str(rr.get("evidence_ledger_ref") or rr.get("ledger_tip") or ""),
    "live_verify": lv,
}))
PY
  )"
  w_status="$(printf '%s' "$w_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["status"])')"
  w_detail="$(printf '%s' "$w_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["detail"])')"
  w_guidance="$(printf '%s' "$w_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["guidance"])')"
  w_health_url="$(printf '%s' "$w_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["health_url"])')"
  WORKER_VERSION_ID="$(printf '%s' "$w_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["version_id"])')"
  NOOP="$(printf '%s' "$w_parsed" | python3 -c 'import json,sys; print("true" if json.load(sys.stdin)["noop"] else "false")')"
  REPO_TAG="$(printf '%s' "$w_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["repo_tag"])')"
  RELEASE_TAG="$(printf '%s' "$w_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["unit_tag"])')"
  RELEASE_URL="$(printf '%s' "$w_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["release_url"])')"
  LEDGER_REF="$(printf '%s' "$w_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["ledger_ref"])')"
  LIVE_VERIFY_JSON="$(printf '%s' "$w_parsed" | python3 -c 'import json,sys; print(json.dumps(json.load(sys.stdin)["live_verify"]))')"

  if [[ $w_rc -eq 0 ]]; then
    save_idempotency_record
    update_gh_deployment_status "success" "${w_health_url:-${VERIFY_URL:-$RELEASE_URL}}"
    write_result "released" "" 0
  elif [[ $w_rc -eq 3 ]]; then
    FIX_FORWARD_NOTE="$w_guidance"
    update_gh_deployment_status "failure" "${w_health_url:-$VERIFY_URL}"
    write_result "refused" "${w_detail:-delivery-worker-release refused (exit 3)}" 3
  elif [[ $w_rc -eq 1 && $w_status == "verify-failed" ]]; then
    if [[ -n $w_guidance ]]; then
      FIX_FORWARD_NOTE="$w_guidance"
    elif [[ $FIX_FORWARD -eq 1 ]]; then
      FIX_FORWARD_NOTE="Fix-forward required: no release tag was minted. Land a new patch commit on main and promote a new SemVer tag linked to this failed attempt (${RUN_ID:-manual})."
    fi
    update_gh_deployment_status "failure" "${w_health_url:-$VERIFY_URL}"
    write_result "verify-failed" "${w_detail:-live verification failed (delivery-worker-release)}" 1
  elif [[ $w_rc -eq 1 ]]; then
    FIX_FORWARD_NOTE="$w_guidance"
    update_gh_deployment_status "failure" "${w_health_url:-$VERIFY_URL}"
    write_result "${w_status:-failed}" "${w_detail:-delivery-worker-release failed (exit 1)}" 1
  else
    FIX_FORWARD_NOTE="$w_guidance"
    update_gh_deployment_status "failure" "${w_health_url:-$VERIFY_URL}"
    write_result "failed" "${w_detail:-delivery-worker-release failed (exit $w_rc)}" "$w_rc"
  fi
fi

# --- Step 6b: Delegate binary-only github-release to M5 delivery-binary-release.sh ---
# Enforces digest verify -> fleet release -> idempotent upload + API digest verify (no install, #28192).
if [[ $LEGACY_PROMOTE -eq 0 && $DEST_CLASS == "github-release" && ($ARTIFACT_TYPE == "release-asset" || (-z $ARTIFACT_TYPE && $KIND == "binary")) && -f $BINARY_RELEASE_SCRIPT ]]; then
  ADAPTER_NAME="delivery-binary-release.sh"
  INSTALL_PERFORMED="false"
  adapter_channel="$(resolve_adapter_channel)"
  adapter_ref="$(resolve_adapter_ref)"
  adapter_units_json="$(resolve_units_json)"
  if [[ $NO_LATEST -eq 1 && $adapter_channel != "production" ]]; then
    fail_usage "--no-latest is only valid with production channel"
  fi
  adapter_checks="${TMP_CLEANUP_DIR}/binary-checks.json"
  adapter_ev="${TMP_CLEANUP_DIR}/binary-evidence.json"
  adapter_res="${TMP_CLEANUP_DIR}/binary-result.json"
  adapter_out="${TMP_CLEANUP_DIR}/binary.out"
  write_adapter_checks_file "$adapter_checks"

  eff_sha256_file=""
  if [[ -n $SHA256_FILE ]]; then
    eff_sha256_file="$SHA256_FILE"
  elif [[ -f "${ARTIFACT}.sha256" ]]; then
    eff_sha256_file="${ARTIFACT}.sha256"
  else
    eff_sha256_file="${TMP_CLEANUP_DIR}/artifact.sha256"
    printf '%s  %s\n' "$actual_hex" "$(basename -- "$ARTIFACT")" >"$eff_sha256_file"
  fi

  b_args=(
    --unit "$UNIT"
    --sha "$SHA"
    --artifact-file "$ARTIFACT"
    --sha256-file "$eff_sha256_file"
    --expected-sha256 "$ARTIFACT_DIGEST"
    --channel "$adapter_channel"
    --ref "$adapter_ref"
    --env "$ENVIRONMENT"
    --class "$CHANGE_CLASS"
    --units-json "$adapter_units_json"
    --repo "$REPO"
    --repo-dir "$REPO_DIR"
    --remote "$REMOTE"
    --fleet-bin "$FLEET_BIN"
    --gh-bin "$GH_BIN"
    --sha256-bin "$SHA256_BIN"
    --actor "$ACTOR"
    --run-attempt "$RUN_ATTEMPT"
    --checks-file "$adapter_checks"
    --evidence-out "$adapter_ev"
    --result-out "$adapter_res"
    --now "$NOW_ISO"
  )
  if [[ -n $BATCH_ID ]]; then b_args+=(--batch "$BATCH_ID"); fi
  if [[ -n $ASSET_NAME ]]; then b_args+=(--asset-name "$ASSET_NAME"); fi
  if [[ -n $INPUT_HASH ]]; then
    b_input_hash="$INPUT_HASH"
    if [[ $b_input_hash =~ ^[0-9a-fA-F]{64}$ ]]; then
      b_input_hash="sha256:${b_input_hash,,}"
    fi
    b_args+=(--input-hash "$b_input_hash")
  fi
  if [[ $RUN_ID =~ ^[0-9]+$ ]]; then b_args+=(--run-id "$RUN_ID"); fi
  if [[ -n $RUN_URL ]]; then b_args+=(--run-url "$RUN_URL"); fi
  if [[ $NO_GITHUB -eq 1 ]]; then b_args+=(--no-github); fi
  if [[ $NO_LATEST -eq 1 && $adapter_channel == "production" ]]; then b_args+=(--no-latest); fi
  if [[ $DRY_RUN -eq 1 ]]; then b_args+=(--dry-run); fi

  deploy_t0="$(date +%s)"
  set +e
  bash "$BINARY_RELEASE_SCRIPT" "${b_args[@]}" >"$adapter_out"
  b_rc=$?
  set -e
  deploy_t1="$(date +%s)"
  DEPLOY_S=$((deploy_t1 - deploy_t0))

  b_parse_src="$adapter_res"
  if [[ ! -s $b_parse_src ]]; then b_parse_src="$adapter_out"; fi
  b_parsed="$(
    UNIT="$UNIT" ARTIFACT_DIGEST="$ARTIFACT_DIGEST" NOW_ISO="$NOW_ISO" \
      python3 - "$b_parse_src" <<'PY'
import json, os, sys
from pathlib import Path
raw = Path(sys.argv[1]).read_text(encoding="utf-8", errors="replace").strip()
try:
    d = json.loads(raw)
except Exception:
    d = {}
if not isinstance(d, dict):
    d = {}
unit = os.environ["UNIT"]
rr = d.get("release_result") if isinstance(d.get("release_result"), dict) else {}
unit_tags = rr.get("unit_tags") if isinstance(rr.get("unit_tags"), dict) else {}
pre_tags = rr.get("prerelease_tags") if isinstance(rr.get("prerelease_tags"), dict) else {}
utag = str(d.get("tag") or unit_tags.get(unit) or pre_tags.get(unit) or rr.get("repo_tag") or "")
release_urls = rr.get("release_urls") if isinstance(rr.get("release_urls"), dict) else {}
rurl = (
    release_urls.get(utag)
    or release_urls.get(unit)
    or (next(iter(release_urls.values()), "") if release_urls else "")
    or str(rr.get("release_url") or "")
)
api_digest = str(d.get("asset_api_digest") or "")
upload_action = str(d.get("upload_action") or "")
status = str(d.get("status") or "")
lv = None
if status == "ok" and api_digest:
    lv = {
        "kind": "github-release-published",
        "url": str(rurl),
        "expect": os.environ["ARTIFACT_DIGEST"],
        "observed": api_digest,
        "ok": api_digest == os.environ["ARTIFACT_DIGEST"],
        "install_performed": False,
        "at": os.environ["NOW_ISO"],
    }
print(json.dumps({
    "status": status,
    "code": str(d.get("code") or ""),
    "detail": str(d.get("detail") or ""),
    "noop": bool(rr.get("noop", False)),
    "repo_tag": str(rr.get("repo_tag") or ""),
    "unit_tag": utag,
    "release_url": str(rurl),
    "ledger_ref": str(rr.get("evidence_ledger_ref") or rr.get("ledger_tip") or ""),
    "upload_action": upload_action,
    "asset_api_digest": api_digest,
    "live_verify": lv,
}))
PY
  )"
  b_detail="$(printf '%s' "$b_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["detail"])')"
  NOOP="$(printf '%s' "$b_parsed" | python3 -c 'import json,sys; print("true" if json.load(sys.stdin)["noop"] else "false")')"
  REPO_TAG="$(printf '%s' "$b_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["repo_tag"])')"
  RELEASE_TAG="$(printf '%s' "$b_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["unit_tag"])')"
  RELEASE_URL="$(printf '%s' "$b_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["release_url"])')"
  LEDGER_REF="$(printf '%s' "$b_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["ledger_ref"])')"
  UPLOAD_ACTION="$(printf '%s' "$b_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["upload_action"])')"
  ASSET_API_DIGEST="$(printf '%s' "$b_parsed" | python3 -c 'import json,sys; print(json.load(sys.stdin)["asset_api_digest"])')"
  LIVE_VERIFY_JSON="$(printf '%s' "$b_parsed" | python3 -c 'import json,sys; print(json.dumps(json.load(sys.stdin)["live_verify"]))')"

  if [[ $b_rc -eq 0 ]]; then
    save_idempotency_record
    update_gh_deployment_status "success" "$RELEASE_URL"
    write_result "released" "" 0
  elif [[ $b_rc -eq 3 ]]; then
    update_gh_deployment_status "failure" ""
    write_result "refused" "${b_detail:-delivery-binary-release refused (exit 3)}" 3
  else
    update_gh_deployment_status "failure" ""
    write_result "failed" "${b_detail:-delivery-binary-release failed (exit $b_rc)}" "$b_rc"
  fi
fi

# Build a normalized fleet-release-evidence/v1 envelope matching M2's attest.rs.
# Never fabricates live_verify.ok=true: only release-asset / none skip pre-tag
# live_verify in M2; units requiring live verification pass through ev.live_verify.
RELEASE_EVIDENCE="${TMP_CLEANUP_DIR}/release-evidence.json"
UNIT="$UNIT" SHA="$SHA" INPUT_HASH="$INPUT_HASH" ARTIFACT_DIGEST="$ARTIFACT_DIGEST" \
  EVIDENCE="$EVIDENCE" KIND="$KIND" DEST_CLASS="$DEST_CLASS" CHANNEL="$CHANNEL" \
  ARTIFACT_TYPE="$ARTIFACT_TYPE" VERIFY_KIND="$VERIFY_KIND" VERIFY_URL="$VERIFY_URL" \
  VERIFY_CMD="$VERIFY_CMD" ENVIRONMENT="$ENVIRONMENT" ACTOR="$ACTOR" \
  FLEET_VERSION="$FLEET_VERSION" NOW_ISO="$NOW_ISO" BATCH_ID="$BATCH_ID" \
  RUN_ID="$RUN_ID" RUN_ATTEMPT="$RUN_ATTEMPT" RUN_URL="$RUN_URL" \
  BUILD_S="$BUILD_S" TEST_S="$TEST_S" \
  python3 - <<'PY' >"$RELEASE_EVIDENCE"
import json, os
from pathlib import Path

src = json.loads(Path(os.environ["EVIDENCE"]).read_text(encoding="utf-8"))
dest_class = os.environ["DEST_CLASS"] or (
    (src.get("destination") or {}).get("class") if isinstance(src.get("destination"), dict) else ""
) or os.environ["KIND"]
artifact_type = os.environ["ARTIFACT_TYPE"] or str(src.get("artifact_kind") or os.environ["KIND"])
verify_kind = os.environ["VERIFY_KIND"]
# M2 attest.rs skips pre-tag live_verify ONLY for destination.class in {"release-asset", "none"}.
if dest_class == "github-release" and artifact_type == "release-asset":
    ev_dest_class = "release-asset"
elif verify_kind == "none" and not os.environ["VERIFY_URL"] and not os.environ["VERIFY_CMD"]:
    ev_dest_class = "none"
else:
    ev_dest_class = dest_class

run_id_raw = os.environ["RUN_ID"].strip()
run_obj = src.get("run") if isinstance(src.get("run"), dict) and isinstance(src["run"].get("id"), int) else (
    {
        "id": int(run_id_raw),
        "attempt": int(os.environ["RUN_ATTEMPT"] or "1"),
        "url": os.environ["RUN_URL"] or None,
    }
    if run_id_raw.isdigit()
    else None
)

input_hash = os.environ["INPUT_HASH"].strip()
if input_hash and not input_hash.startswith("sha256:"):
    input_hash = f"sha256:{input_hash}"

checks_out = []
for c in src.get("checks", []):
    if not isinstance(c, dict):
        continue
    cid = c.get("run_id")
    checks_out.append({
        "name": str(c.get("name", "")),
        "kind": c.get("kind"),
        "run_id": cid if isinstance(cid, int) else (int(run_id_raw) if run_id_raw.isdigit() else None),
        "run_url": c.get("run_url") or os.environ["RUN_URL"] or None,
        "conclusion": str(c.get("conclusion", "")),
        "head_sha": str(c.get("head_sha", os.environ["SHA"])),
        "required": bool(c.get("required", True)),
    })

timings_src = src.get("timings") if isinstance(src.get("timings"), dict) else {}
env_val = os.environ["ENVIRONMENT"] or None
channel_val = os.environ["CHANNEL"] or (
    (src.get("destination") or {}).get("channel") if isinstance(src.get("destination"), dict) else None
)

doc = {
    "schema": "fleet-release-evidence/v1",
    "unit": os.environ["UNIT"],
    "sha": os.environ["SHA"],
    "batch": src.get("batch") or os.environ["BATCH_ID"] or None,
    "input_hash": input_hash or None,
    "artifact_digest": os.environ["ARTIFACT_DIGEST"],
    "artifact_kind": artifact_type,
    "version": src.get("version") or None,
    "reported_version": src.get("reported_version") or None,
    "tag": src.get("tag") or None,
    "checks": checks_out,
    "outcome": "success",
    "destination": {
        "class": ev_dest_class,
        "env": env_val,
        "channel": channel_val,
    },
    "live_verify": src.get("live_verify") if isinstance(src.get("live_verify"), dict) else None,
    "timings": {
        "queue_s": float(timings_src.get("queue_s", 0) or 0),
        "build_s": float(timings_src.get("build_s", os.environ["BUILD_S"]) or 0),
        "test_s": float(timings_src.get("test_s", os.environ["TEST_S"]) or 0),
        "deploy_s": float(timings_src.get("deploy_s", 0) or 0),
    },
    "actor": str(src.get("actor") or os.environ["ACTOR"]),
    "tool": str(src.get("tool") or f"fleet:{os.environ['FLEET_VERSION']}"),
    "at": str(src.get("at") or os.environ["NOW_ISO"]),
    "run": run_obj,
}
print(json.dumps(doc, indent=2, sort_keys=True))
PY

# --- Step 6: Promote via Fleet release engine (retry ONLY exit code 4) ---
deploy_t0="$(date +%s)"
fleet_verb="release"
if [[ $ENVIRONMENT == "prerelease" ]]; then
  fleet_verb="pre-release"
fi
fleet_args=(
  "$fleet_verb"
  --unit "$UNIT"
  --sha "$SHA"
  --artifact "$ARTIFACT_DIGEST"
  --evidence "$RELEASE_EVIDENCE"
  --ref "$SOURCE_REF"
  --env "$ENVIRONMENT"
  --format json
  --repo "$REPO"
  --repo-dir "$REPO_DIR"
)
if [[ -n $CHANNEL ]]; then
  fleet_args+=(--channel "$CHANNEL")
fi
if [[ -n $INPUT_HASH ]]; then
  input_hash_arg="$INPUT_HASH"
  if [[ $input_hash_arg =~ ^[0-9a-fA-F]{64}$ ]]; then
    input_hash_arg="sha256:${input_hash_arg,,}"
  fi
  fleet_args+=(--input-hash "$input_hash_arg")
fi
if [[ $DRY_RUN -eq 1 ]]; then
  fleet_args+=(--dry-run)
fi

fleet_out=""
fleet_rc=0
for attempt in $(seq 1 "$MAX_ATTEMPTS"); do
  set +e
  fleet_out="$("$FLEET_BIN" "${fleet_args[@]}")"
  fleet_rc=$?
  set -e
  if [[ $fleet_rc -eq 0 ]]; then
    break
  elif [[ $fleet_rc -eq 4 && $attempt -lt $MAX_ATTEMPTS ]]; then
    sleep_s=$((attempt * RETRY_BASE_SECONDS))
    printf 'delivery-promote-unit: retryable fleet %s exit 4 (attempt %d/%d); sleeping %ds\n' "$fleet_verb" "$attempt" "$MAX_ATTEMPTS" "$sleep_s" >&2
    if ((sleep_s > 0)); then sleep "$sleep_s"; fi
    continue
  else
    break
  fi
done
deploy_t1="$(date +%s)"
DEPLOY_S=$((deploy_t1 - deploy_t0))

if [[ $fleet_rc -eq 3 ]]; then
  record_failed_attempt "fleet ${fleet_verb} refused (exit 3)"
  update_gh_deployment_status "failure" ""
  write_result "refused" "fleet ${fleet_verb} refused (exit 3)" 3
elif [[ $fleet_rc -ne 0 ]]; then
  record_failed_attempt "fleet ${fleet_verb} failed (exit ${fleet_rc})"
  update_gh_deployment_status "failure" ""
  write_result "failed" "fleet ${fleet_verb} failed (exit $fleet_rc)" 1
fi

parsed_rel="$(
  UNIT="$UNIT" FLEET_OUT="$fleet_out" \
    python3 - <<'PY'
import json, os
try:
    d = json.loads(os.environ["FLEET_OUT"])
except Exception:
    print("INVALID")
    raise SystemExit(1)
unit = os.environ["UNIT"]
unit_tags = d.get("unit_tags") if isinstance(d.get("unit_tags"), dict) else {}
pre_tags = d.get("prerelease_tags") if isinstance(d.get("prerelease_tags"), dict) else {}
utag = unit_tags.get(unit) or pre_tags.get(unit) or d.get("repo_tag") or ""
release_urls = d.get("release_urls") if isinstance(d.get("release_urls"), dict) else {}
rurl = (
    release_urls.get(utag)
    or release_urls.get(unit)
    or (next(iter(release_urls.values()), "") if release_urls else "")
    or str(d.get("release_url") or "")
)
ledger_ref = str(d.get("evidence_ledger_ref") or d.get("ledger_tip") or "")
print(json.dumps({
    "noop": bool(d.get("noop", False)),
    "repo_tag": str(d.get("repo_tag") or ""),
    "unit_tag": str(utag),
    "release_url": str(rurl),
    "evidence_ledger_ref": ledger_ref,
}))
PY
)" || {
  record_failed_attempt "fleet ${fleet_verb} returned non-JSON output"
  update_gh_deployment_status "failure" ""
  write_result "failed" "fleet ${fleet_verb} returned non-JSON output" 1
}

NOOP="$(printf '%s' "$parsed_rel" | python3 -c 'import json,sys; print("true" if json.load(sys.stdin)["noop"] else "false")')"
REPO_TAG="$(printf '%s' "$parsed_rel" | python3 -c 'import json,sys; print(json.load(sys.stdin)["repo_tag"])')"
RELEASE_TAG="$(printf '%s' "$parsed_rel" | python3 -c 'import json,sys; print(json.load(sys.stdin)["unit_tag"])')"
RELEASE_URL="$(printf '%s' "$parsed_rel" | python3 -c 'import json,sys; print(json.load(sys.stdin)["release_url"])')"
LEDGER_REF="$(printf '%s' "$parsed_rel" | python3 -c 'import json,sys; print(json.load(sys.stdin)["evidence_ledger_ref"])')"

# --- Step 7: Live version & health verification ---
verify_t0="$(date +%s)"
verify_ok=1
verify_kind="release-check"
verify_observed=""
if [[ -z $VERIFY_EXPECT || $VERIFY_EXPECT == "source_sha" ]]; then
  verify_expect_eff="$SHA"
else
  verify_expect_eff="$VERIFY_EXPECT"
fi

if [[ $DRY_RUN -eq 1 ]]; then
  verify_kind="dry-run-skipped"
  verify_observed="dry-run"
elif [[ -n $VERIFY_CMD ]]; then
  verify_kind="verify-cmd"
  set +e
  verify_observed="$(UNIT="$UNIT" SHA="$SHA" RELEASE_TAG="$RELEASE_TAG" RELEASE_URL="$RELEASE_URL" bash -c "$VERIFY_CMD" 2>&1)"
  vrc=$?
  set -e
  if [[ $vrc -ne 0 ]]; then verify_ok=0; fi
elif [[ -n $VERIFY_URL ]]; then
  verify_kind="http-version"
  set +e
  verify_observed="$("$CURL_BIN" -fsS --max-time 10 "$VERIFY_URL" 2>&1)"
  vrc=$?
  set -e
  if [[ $vrc -ne 0 ]]; then
    verify_ok=0
  elif [[ -n $verify_expect_eff && $verify_observed != *"$verify_expect_eff"* && $verify_observed != *"${SHA:0:12}"* ]]; then
    verify_ok=0
  fi
else
  # Binary-only units: deploy == publish to GitHub Release, not install.
  verify_kind="github-release-published"
  if [[ -z $RELEASE_TAG && -z $RELEASE_URL ]]; then
    verify_ok=0
    verify_observed="missing tag and release_url"
  else
    verify_observed="${RELEASE_TAG:-$RELEASE_URL}"
  fi
fi
verify_t1="$(date +%s)"
VERIFY_S=$((verify_t1 - verify_t0))

LIVE_VERIFY_JSON="$(
  KIND="$verify_kind" URL="${VERIFY_URL:-$RELEASE_URL}" EXPECT="$verify_expect_eff" \
    OBS="$verify_observed" OK="$verify_ok" AT="$NOW_ISO" \
    python3 - <<'PY'
import json, os
print(json.dumps({
    "kind": os.environ["KIND"],
    "url": os.environ["URL"],
    "expect": os.environ["EXPECT"],
    "observed": os.environ["OBS"][:500],
    "ok": os.environ["OK"] == "1",
    "at": os.environ["AT"],
}))
PY
)"

if [[ $verify_ok -ne 1 ]]; then
  if [[ $FIX_FORWARD -eq 1 ]]; then
    FIX_FORWARD_NOTE="Fix-forward required: do NOT re-tag ${RELEASE_TAG:-failed version}. Land a new patch commit on main and promote a new SemVer tag linked to this failed attempt (${RUN_ID:-manual})."
  fi
  record_failed_attempt "live verification failed (${verify_kind})"
  update_gh_deployment_status "failure" "${VERIFY_URL:-$RELEASE_URL}"
  write_result "verify-failed" "live verification failed (${verify_kind})" 1
fi

# Save local idempotency record if configured.
save_idempotency_record

update_gh_deployment_status "success" "${VERIFY_URL:-$RELEASE_URL}"
write_result "released" "" 0
