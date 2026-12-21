#!/usr/bin/env bash
# delivery-worker-release.sh — Cloudflare Worker deploy -> live /version verify
# -> Fleet release attestation adapter (closes #28193 sequencing gap).
#
# Sequence enforced:
#   (a) Enforce production origin/main ref + reachability guard and ancestry
#       guard (refuse overwriting a newer serving SHA with an older/diverged SHA).
#   (b) Deploy via .github/scripts/cf-worker-version-release.sh (upload -> stage
#       0% -> check /version -> promote 100%) or --deploy-cmd override.
#   (c) Verify live /version returns exact target SHA and HTTP OK. On failure,
#       record `fleet release attempt --outcome failed`, emit `verify-failed`
#       JSON with rollback/fix-forward guidance, and exit 1 (NEVER mint a
#       clean release tag).
#   (d) Only AFTER live_verify.ok == true, construct fleet-release-evidence/v1
#       with the real live_verify record and invoke `fleet release` (production)
#       or `fleet pre-release` (prerelease), verifying idempotent ReleaseResult
#       JSON.
#
# Operator script argument contract (#3352):
#   Declares every option below and parses strictly before any subprocess,
#   network request, file write, or deploy step. Unknown flags, --opt=value,
#   duplicate flags, missing/empty values, and stray positionals exit 2.
#   --dry-run is honored on every code path (no deploy, no ledger mutation).
#
# Options:
#   --unit <id>                   (required) unit id in deploy/units.json
#   --sha <40-hex>                (required) full target commit SHA
#   --artifact-digest <sha256:..> (required) sha256:<64-hex> artifact digest
#   --channel <production|prerelease>  (default: production)
#   --ref <branch>                (default: main)
#   --env <env>                   (default: matches --channel)
#   --class <feature|fix>         (default: fix)
#   --units-json <path>           (default: deploy/units.json)
#   --health-url <https://...>    (default: verify.url from --units-json)
#   --worker-name <name>          (default: --unit)
#   --deployed-sha <40-hex>       Override serving SHA for ancestry guard
#   --deploy-cmd <path>           Executable override instead of cf-worker script
#   --cf-release-script <path>    Path to cf-worker-version-release.sh
#   --wrangler-bin <path>         (default: wrangler)
#   --curl-bin <path>             (default: curl)
#   --fleet-bin <path>            (default: fleet)
#   --repo <owner/name>           GitHub repo slug passed to fleet
#   --repo-dir <dir>              (default: .)
#   --remote <name>               (default: origin)
#   --ledger-ref <ref>            Optional ledger ref passed to fleet
#   --secrets-file <path>         Passed to cf-worker-version-release.sh
#   --version-checker <path>      Passed to cf-worker-version-release.sh
#   --version-id <uuid>           Passed to cf-worker-version-release.sh
#   --input-hash <sha256:..>      Optional M1 input_hash digest
#   --checks-file <path>          Optional JSON array of EvidenceCheck objects
#   --check-name <name>           Default check name (default: worker-verify)
#   --run-id <uint>               Optional CI run id (fallback: $GITHUB_RUN_ID)
#   --run-attempt <uint>          Optional CI run attempt (default: 1)
#   --run-url <url>               Optional CI run URL
#   --actor <slug>                Optional actor (fallback: $GITHUB_ACTOR)
#   --batch <id>                  Optional batch id (default: --sha)
#   --attempts <1..100>           Deploy gate attempts (default: 20)
#   --delay-seconds <0..60>       Deploy gate delay (default: 6)
#   --verify-attempts <1..100>    Post-deploy verify attempts (default: 5)
#   --verify-delay-seconds <0..60> Post-deploy verify delay (default: 2)
#   --evidence-out <path>         Write fleet-release-evidence/v1 JSON here
#   --result-out <path>           Write fleet-worker-delivery/v1 JSON here
#   --github-output <path>        Append key=value outputs here
#   --no-github                   Pass --no-github to fleet
#   --no-latest                   Pass --no-latest to fleet release (prod only)
#   --dry-run                     Validate guards and print plan only
#   --now <iso8601>               Override RFC 3339 UTC timestamp (tests)
#   -h, --help                    Show this help and exit 0
#
# Exit codes:
#   0  ok (or dry-run plan succeeded)
#   1  deploy or live /version verification failed (no clean tag minted)
#   2  usage / argument error
#   3  refused (production guard, ancestry guard, or fleet refusal)
#   4+ propagated fleet exit code (e.g. 4 retryable CAS, 5 backend error)

set -euo pipefail
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

usage() {
  sed -n '2,70p' "$0" | sed 's/^# \{0,1\}//' >&2
}

usage_error() {
  printf 'delivery-worker-release: usage error: %s\n' "$1" >&2
  exit 2
}

UNIT=""
SHA=""
ARTIFACT_DIGEST=""
CHANNEL="production"
REF_NAME="main"
ENV_NAME=""
CHANGE_CLASS="fix"
UNITS_JSON="deploy/units.json"
HEALTH_URL=""
WORKER_NAME=""
DEPLOYED_SHA=""
DEPLOY_CMD=""
CF_RELEASE_SCRIPT="${SCRIPT_DIR}/cf-worker-version-release.sh"
WRANGLER_BIN="wrangler"
CURL_BIN="curl"
FLEET_BIN="fleet"
GH_REPO=""
REPO_DIR="."
REMOTE="origin"
LEDGER_REF=""
SECRETS_FILE=""
VERSION_CHECKER=""
VERSION_ID=""
INPUT_HASH=""
CHECKS_FILE=""
CHECK_NAME="worker-verify"
RUN_ID="${GITHUB_RUN_ID:-}"
RUN_ATTEMPT="${GITHUB_RUN_ATTEMPT:-1}"
RUN_URL=""
ACTOR="${GITHUB_ACTOR:-fleet-release-bot}"
BATCH=""
ATTEMPTS="20"
DELAY_SECONDS="6"
VERIFY_ATTEMPTS="5"
VERIFY_DELAY_SECONDS="2"
EVIDENCE_OUT=""
RESULT_OUT=""
GITHUB_OUTPUT_FILE=""
NO_GITHUB=false
NO_LATEST=false
DRY_RUN=false
NOW_ISO=""

declare -A SEEN=()

mark_seen() {
  local opt="$1"
  if [[ -n ${SEEN[$opt]:-} ]]; then
    usage_error "duplicate option: $opt"
  fi
  SEEN["$opt"]=1
}

while (($#)); do
  opt="$1"
  case "$opt" in
  -h | --help)
    if (($# > 1)); then
      usage_error "unexpected argument alongside $opt: $2"
    fi
    sed -n '2,70p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
    ;;
  --no-github)
    mark_seen "$opt"
    NO_GITHUB=true
    shift
    ;;
  --no-latest)
    mark_seen "$opt"
    NO_LATEST=true
    shift
    ;;
  --dry-run)
    mark_seen "$opt"
    DRY_RUN=true
    shift
    ;;
  --unit | --sha | --artifact-digest | --channel | --ref | --env | --class | \
    --units-json | --health-url | --worker-name | --deployed-sha | --deploy-cmd | \
    --cf-release-script | --wrangler-bin | --curl-bin | --fleet-bin | --repo | \
    --repo-dir | --remote | --ledger-ref | --secrets-file | --version-checker | \
    --version-id | --input-hash | --checks-file | --check-name | --run-id | \
    --run-attempt | --run-url | --actor | --batch | --attempts | --delay-seconds | \
    --verify-attempts | --verify-delay-seconds | --evidence-out | --result-out | \
    --github-output | --now)
    mark_seen "$opt"
    if (($# < 2)) || [[ -z $2 ]]; then
      usage_error "$opt requires a non-empty value"
    fi
    val="$2"
    case "$opt" in
    --unit) UNIT="$val" ;;
    --sha) SHA="$val" ;;
    --artifact-digest) ARTIFACT_DIGEST="$val" ;;
    --channel) CHANNEL="$val" ;;
    --ref) REF_NAME="$val" ;;
    --env) ENV_NAME="$val" ;;
    --class) CHANGE_CLASS="$val" ;;
    --units-json) UNITS_JSON="$val" ;;
    --health-url) HEALTH_URL="$val" ;;
    --worker-name) WORKER_NAME="$val" ;;
    --deployed-sha) DEPLOYED_SHA="$val" ;;
    --deploy-cmd) DEPLOY_CMD="$val" ;;
    --cf-release-script) CF_RELEASE_SCRIPT="$val" ;;
    --wrangler-bin) WRANGLER_BIN="$val" ;;
    --curl-bin) CURL_BIN="$val" ;;
    --fleet-bin) FLEET_BIN="$val" ;;
    --repo) GH_REPO="$val" ;;
    --repo-dir) REPO_DIR="$val" ;;
    --remote) REMOTE="$val" ;;
    --ledger-ref) LEDGER_REF="$val" ;;
    --secrets-file) SECRETS_FILE="$val" ;;
    --version-checker) VERSION_CHECKER="$val" ;;
    --version-id) VERSION_ID="$val" ;;
    --input-hash) INPUT_HASH="$val" ;;
    --checks-file) CHECKS_FILE="$val" ;;
    --check-name) CHECK_NAME="$val" ;;
    --run-id) RUN_ID="$val" ;;
    --run-attempt) RUN_ATTEMPT="$val" ;;
    --run-url) RUN_URL="$val" ;;
    --actor) ACTOR="$val" ;;
    --batch) BATCH="$val" ;;
    --attempts) ATTEMPTS="$val" ;;
    --delay-seconds) DELAY_SECONDS="$val" ;;
    --verify-attempts) VERIFY_ATTEMPTS="$val" ;;
    --verify-delay-seconds) VERIFY_DELAY_SECONDS="$val" ;;
    --evidence-out) EVIDENCE_OUT="$val" ;;
    --result-out) RESULT_OUT="$val" ;;
    --github-output) GITHUB_OUTPUT_FILE="$val" ;;
    --now) NOW_ISO="$val" ;;
    esac
    shift 2
    ;;
  *=*)
    usage_error "--opt=value is not supported: $opt"
    ;;
  *)
    usage_error "unexpected argument: $opt"
    ;;
  esac
done

# Strict validation before any subprocess, network request, or file write.
[[ -n ${SEEN[--unit]:-} ]] || usage_error "missing required --unit"
[[ -n ${SEEN[--sha]:-} ]] || usage_error "missing required --sha"
[[ -n "${SEEN["--artifact-digest"]:-}" ]] || usage_error "missing required --artifact-digest"
[[ $UNIT =~ ^[a-z0-9][a-z0-9._-]{0,62}$ ]] || usage_error "invalid --unit: $UNIT"
[[ $SHA =~ ^[0-9a-f]{40}$ ]] || usage_error "--sha must be a 40-char lowercase hex commit SHA"
[[ $ARTIFACT_DIGEST =~ ^sha256:[0-9a-f]{64}$ ]] || usage_error "--artifact-digest must match sha256:<64-lowercase-hex>"
[[ $CHANNEL == "production" || $CHANNEL == "prerelease" ]] || usage_error "--channel must be production|prerelease"
[[ $CHANGE_CLASS == "feature" || $CHANGE_CLASS == "fix" ]] || usage_error "--class must be feature|fix"
if [[ $CHANNEL == "prerelease" && $NO_LATEST == true ]]; then
  usage_error "--no-latest is not valid with --channel prerelease"
fi
if [[ -n $DEPLOYED_SHA && ! $DEPLOYED_SHA =~ ^[0-9a-f]{40}$ ]]; then
  usage_error "--deployed-sha must be a 40-char lowercase hex commit SHA"
fi
if [[ -n $INPUT_HASH && ! $INPUT_HASH =~ ^sha256:[0-9a-f]{64}$ ]]; then
  usage_error "--input-hash must match sha256:<64-lowercase-hex>"
fi
if [[ -n $RUN_ID && ! $RUN_ID =~ ^[0-9]+$ ]]; then
  usage_error "--run-id must be an unsigned integer"
fi
if [[ ! $RUN_ATTEMPT =~ ^[1-9][0-9]*$ ]]; then
  usage_error "--run-attempt must be a positive integer"
fi
[[ $ATTEMPTS =~ ^[1-9][0-9]{0,2}$ ]] && ((10#$ATTEMPTS <= 100)) || usage_error "--attempts must be in 1..100"
[[ $DELAY_SECONDS =~ ^[0-9]{1,2}$ ]] && ((10#$DELAY_SECONDS <= 60)) || usage_error "--delay-seconds must be in 0..60"
[[ $VERIFY_ATTEMPTS =~ ^[1-9][0-9]{0,2}$ ]] && ((10#$VERIFY_ATTEMPTS <= 100)) || usage_error "--verify-attempts must be in 1..100"
[[ $VERIFY_DELAY_SECONDS =~ ^[0-9]{1,2}$ ]] && ((10#$VERIFY_DELAY_SECONDS <= 60)) || usage_error "--verify-delay-seconds must be in 0..60"
[[ $REMOTE =~ ^[A-Za-z0-9][A-Za-z0-9._/-]*$ && $REMOTE != *".."* ]] || usage_error "invalid --remote: $REMOTE"
if [[ -n $GH_REPO && ! $GH_REPO =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]]; then
  usage_error "invalid --repo (expected owner/name): $GH_REPO"
fi
version_uuid_re='^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$'
if [[ -n $VERSION_ID && ! $VERSION_ID =~ $version_uuid_re ]]; then
  usage_error "--version-id must be a full Worker version UUID"
fi
if [[ ! -d $REPO_DIR ]]; then
  usage_error "--repo-dir does not exist or is not a directory: $REPO_DIR"
fi
if [[ ! -f $UNITS_JSON || ! -r $UNITS_JSON ]]; then
  usage_error "--units-json is not a readable regular file: $UNITS_JSON"
fi
if [[ -n $CHECKS_FILE && (! -f $CHECKS_FILE || -L $CHECKS_FILE) ]]; then
  usage_error "--checks-file must be a regular non-symlink file: $CHECKS_FILE"
fi
if [[ -n $SECRETS_FILE && (! -f $SECRETS_FILE || -L $SECRETS_FILE) ]]; then
  usage_error "--secrets-file must be a regular non-symlink file: $SECRETS_FILE"
fi
if [[ -n $VERSION_CHECKER && (! -f $VERSION_CHECKER || -L $VERSION_CHECKER) ]]; then
  usage_error "--version-checker must be a regular non-symlink file: $VERSION_CHECKER"
fi
if [[ -n $DEPLOY_CMD && (! -f $DEPLOY_CMD || ! -x $DEPLOY_CMD) ]]; then
  usage_error "--deploy-cmd is not an executable regular file: $DEPLOY_CMD"
fi

check_output_file() {
  local label="$1" path="$2"
  [[ -z $path ]] && return 0
  if [[ $path == -* || -L $path ]]; then
    usage_error "$label must be a regular non-symlink file path: $path"
  elif [[ -e $path ]]; then
    [[ -f $path && -w $path ]] || usage_error "$label is not a writable regular file: $path"
  else
    local d
    d="$(dirname -- "$path")"
    [[ -d $d && -w $d ]] || usage_error "$label directory does not exist or is not writable: $d"
  fi
}

check_output_file "--evidence-out" "$EVIDENCE_OUT"
check_output_file "--result-out" "$RESULT_OUT"
check_output_file "--github-output" "$GITHUB_OUTPUT_FILE"

[[ -n $ENV_NAME ]] || ENV_NAME="$CHANNEL"
[[ -n $WORKER_NAME ]] || WORKER_NAME="$UNIT"
[[ $WORKER_NAME =~ ^[a-z0-9][a-z0-9-]{0,62}$ ]] || usage_error "invalid --worker-name: $WORKER_NAME"
[[ -n $BATCH ]] || BATCH="$SHA"
[[ -n $NOW_ISO ]] || NOW_ISO="$(date -u +%Y-%m-%dT%H:%M:%SZ)"

# Lookup unit metadata (and default verify.url) from deploy/units.json.
unit_meta="$(
  python3 - "$UNITS_JSON" "$UNIT" <<'PY'
import json, sys
path, unit_id = sys.argv[1], sys.argv[2]
with open(path, encoding="utf-8") as fh:
    data = json.load(fh)
matches = [u for u in data.get("units", []) if isinstance(u, dict) and u.get("id") == unit_id]
if not matches:
    print(f"MISSING", end="")
    sys.exit(0)
u = matches[0]
verify = u.get("verify") or {}
dest = u.get("destination") or {}
print(json.dumps({
    "kind": u.get("kind", ""),
    "dest_class": dest.get("class", ""),
    "verify_kind": verify.get("kind", ""),
    "verify_url": verify.get("url") or "",
    "verify_expect": verify.get("expect") or "",
}))
PY
)"
if [[ $unit_meta == "MISSING" ]]; then
  usage_error "unit '$UNIT' not found in $UNITS_JSON"
fi

if [[ -z $HEALTH_URL ]]; then
  HEALTH_URL="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1]).get("verify_url",""))' "$unit_meta")"
fi
if [[ -z $HEALTH_URL ]]; then
  usage_error "missing --health-url and unit '$UNIT' has no verify.url in $UNITS_JSON"
fi
[[ $HEALTH_URL =~ ^https://[^[:space:]]+$ ]] || usage_error "--health-url must be an HTTPS URL without whitespace"

if [[ -z $DEPLOY_CMD && $DRY_RUN == false ]]; then
  [[ -f $CF_RELEASE_SCRIPT && -r $CF_RELEASE_SCRIPT ]] || usage_error "--cf-release-script not found: $CF_RELEASE_SCRIPT"
fi

TMP_DIR="$(mktemp -d)" || {
  echo "delivery-worker-release: mktemp failed" >&2
  exit 1
}
trap 'rm -rf "$TMP_DIR"' EXIT

emit_json() {
  local payload="$1"
  if [[ -n $RESULT_OUT ]]; then
    printf '%s\n' "$payload" >"$RESULT_OUT"
  fi
  printf '%s\n' "$payload"
}

emit_error_json() {
  local status="$1" code="$2" detail="$3" observed="${4:-}" guidance="${5:-}" attempt_rec="${6:-false}"
  local payload
  payload="$(
    python3 - "$status" "$code" "$UNIT" "$SHA" "$CHANNEL" "$HEALTH_URL" "$detail" "$observed" "$guidance" "$attempt_rec" <<'PY'
import json, sys
status, code, unit, sha, channel, url, detail, observed, guidance, attempt_rec = sys.argv[1:]
obj = {
    "schema": "fleet-worker-delivery/v1",
    "status": status,
    "ok": False,
    "code": code,
    "unit": unit,
    "sha": sha,
    "channel": channel,
    "health_url": url,
    "expected_sha": sha,
    "observed_sha": observed or None,
    "detail": detail,
    "attempt_recorded": attempt_rec == "true",
    "tag_minted": False,
}
if guidance:
    obj["guidance"] = guidance
print(json.dumps(obj, indent=2))
PY
  )"
  emit_json "$payload"
}

append_gh_output() {
  local line="$1"
  if [[ -n $GITHUB_OUTPUT_FILE ]]; then
    printf '%s\n' "$line" >>"$GITHUB_OUTPUT_FILE"
  fi
}

parse_version_sha() {
  python3 -c '
import json, sys
try:
    v = json.load(sys.stdin)
except Exception:
    sys.exit(0)
if isinstance(v, dict):
    val = v.get("version") or v.get("commit") or v.get("sha") or ""
    if isinstance(val, str):
        print(val.strip())
'
}

fetch_live_sha() {
  local body
  body="$("$CURL_BIN" -fsS --max-time 10 "$HEALTH_URL" 2>/dev/null)" || return 1
  printf '%s' "$body" | parse_version_sha
}

record_failed_attempt() {
  local reason="$1"
  local args=(release attempt --unit "$UNIT" --sha "$SHA" --outcome failed --batch "$BATCH" --reason "$reason" --format json --repo-dir "$REPO_DIR" --remote "$REMOTE")
  [[ -n $GH_REPO ]] && args+=(--repo "$GH_REPO")
  [[ -n $LEDGER_REF ]] && args+=(--ledger-ref "$LEDGER_REF")
  if "$FLEET_BIN" "${args[@]}" >/dev/null 2>&1; then
    echo "true"
  else
    echo "false"
  fi
}

# ---------------------------------------------------------------------------
# (a) Production origin/main guard + ancestry guard
# ---------------------------------------------------------------------------
if [[ $CHANNEL == "production" ]]; then
  if [[ $REF_NAME != "main" ]]; then
    emit_error_json "refused" "not-on-main" "production channel requires --ref main (got '$REF_NAME')"
    exit 3
  fi
  if ! git -C "$REPO_DIR" rev-parse --verify "${REMOTE}/main^{commit}" >/dev/null 2>&1; then
    emit_error_json "refused" "not-on-main-unprovable" "cannot resolve ${REMOTE}/main in $REPO_DIR"
    exit 3
  fi
  if ! git -C "$REPO_DIR" merge-base --is-ancestor "$SHA" "${REMOTE}/main" >/dev/null 2>&1; then
    emit_error_json "refused" "not-on-main" "commit $SHA is not reachable from ${REMOTE}/main"
    exit 3
  fi
fi

SERVING_SHA="$DEPLOYED_SHA"
if [[ -z $SERVING_SHA && $DRY_RUN == false ]]; then
  SERVING_SHA="$(fetch_live_sha || true)"
  if [[ ! $SERVING_SHA =~ ^[0-9a-f]{40}$ ]]; then
    SERVING_SHA=""
  fi
fi

if [[ -n $SERVING_SHA && $SERVING_SHA != "$SHA" ]]; then
  if ! git -C "$REPO_DIR" merge-base --is-ancestor "$SERVING_SHA" "$SHA" >/dev/null 2>&1; then
    emit_error_json \
      "refused" \
      "stale-sha" \
      "refusing to overwrite serving SHA $SERVING_SHA with non-descendant SHA $SHA" \
      "$SERVING_SHA" \
      "Deploy a commit descended from $SERVING_SHA (fix-forward from main) or verify git history before retrying."
    exit 3
  fi
fi

RELEASE_VERB="release"
[[ $CHANNEL == "prerelease" ]] && RELEASE_VERB="pre-release"

if [[ $DRY_RUN == true ]]; then
  payload="$(
    python3 - "$UNIT" "$WORKER_NAME" "$SHA" "$ARTIFACT_DIGEST" "$CHANNEL" "$ENV_NAME" "$HEALTH_URL" "$SERVING_SHA" "$RELEASE_VERB" <<'PY'
import json, sys
unit, worker, sha, digest, channel, env, url, serving, verb = sys.argv[1:]
print(json.dumps({
    "schema": "fleet-worker-delivery/v1",
    "status": "dry-run",
    "ok": True,
    "unit": unit,
    "worker": worker,
    "sha": sha,
    "artifact_digest": digest,
    "channel": channel,
    "env": env,
    "health_url": url,
    "serving_sha": serving or None,
    "would_deploy": True,
    "would_verify": True,
    "would_release_verb": verb,
    "tag_minted": False,
}, indent=2))
PY
  )"
  emit_json "$payload"
  exit 0
fi

# ---------------------------------------------------------------------------
# (b) Upload -> stage 0% -> check /version -> promote 100%
# ---------------------------------------------------------------------------
deploy_start_s="$(date +%s)"
deploy_out="${TMP_DIR}/deploy.out"
: >"$deploy_out"

if [[ -n $DEPLOY_CMD ]]; then
  deploy_args=(--worker "$WORKER_NAME" --commit "$SHA" --health-url "$HEALTH_URL" --github-output "$deploy_out")
  [[ -n $VERSION_ID ]] && deploy_args+=(--version-id "$VERSION_ID")
  [[ -n $SECRETS_FILE ]] && deploy_args+=(--secrets-file "$SECRETS_FILE")
  [[ -n $VERSION_CHECKER ]] && deploy_args+=(--version-checker "$VERSION_CHECKER")
  if ! "$DEPLOY_CMD" "${deploy_args[@]}" >&2; then
    recorded="$(record_failed_attempt "deploy-cmd-failed for $WORKER_NAME at $SHA")"
    emit_error_json \
      "deploy-failed" \
      "deploy-failed" \
      "deploy command failed for $WORKER_NAME at $SHA" \
      "" \
      "Previous serving version was left active (or restored by wrangler). Inspect deploy logs and fix forward on main." \
      "$recorded"
    exit 1
  fi
else
  wrangler_resolved="$WRANGLER_BIN"
  if [[ $wrangler_resolved != */* ]]; then
    wrangler_resolved="$(command -v "$wrangler_resolved" || true)"
  fi
  curl_resolved="$CURL_BIN"
  if [[ $curl_resolved != */* ]]; then
    curl_resolved="$(command -v "$curl_resolved" || true)"
  fi
  if [[ -z $wrangler_resolved || ! -x $wrangler_resolved ]]; then
    echo "delivery-worker-release: wrangler binary not executable: $WRANGLER_BIN" >&2
    exit 2
  fi
  if [[ -z $curl_resolved || ! -x $curl_resolved ]]; then
    echo "delivery-worker-release: curl binary not executable: $CURL_BIN" >&2
    exit 2
  fi
  cf_args=(
    --worker "$WORKER_NAME"
    --commit "$SHA"
    --health-url "$HEALTH_URL"
    --wrangler-bin "$wrangler_resolved"
    --curl-bin "$curl_resolved"
    --github-output "$deploy_out"
    --attempts "$ATTEMPTS"
    --delay-seconds "$DELAY_SECONDS"
  )
  [[ -n $SECRETS_FILE ]] && cf_args+=(--secrets-file "$SECRETS_FILE")
  [[ -n $VERSION_CHECKER ]] && cf_args+=(--version-checker "$VERSION_CHECKER")
  [[ -n $VERSION_ID ]] && cf_args+=(--version-id "$VERSION_ID")
  if ! bash "$CF_RELEASE_SCRIPT" "${cf_args[@]}" >&2; then
    recorded="$(record_failed_attempt "cf-worker-version-release failed for $WORKER_NAME at $SHA")"
    emit_error_json \
      "deploy-failed" \
      "deploy-failed" \
      "cf-worker-version-release.sh failed for $WORKER_NAME at $SHA" \
      "" \
      "cf-worker-version-release.sh restores the previous version on staging/gate/promotion failure. Inspect Wrangler output and fix forward on main." \
      "$recorded"
    exit 1
  fi
fi

deployed_version_id="$(awk -F= '$1=="version_id"{print $2}' "$deploy_out" | tail -n 1 || true)"
deploy_end_s="$(date +%s)"
deploy_elapsed_s="$((deploy_end_s - deploy_start_s))"

# ---------------------------------------------------------------------------
# (c) Live /version verification (must equal exact target SHA)
# ---------------------------------------------------------------------------
observed_sha=""
verified=false
for ((i = 1; i <= VERIFY_ATTEMPTS; i++)); do
  observed_sha="$(fetch_live_sha || true)"
  if [[ $observed_sha == "$SHA" ]]; then
    verified=true
    break
  fi
  if ((i < VERIFY_ATTEMPTS && 10#$VERIFY_DELAY_SECONDS > 0)); then
    sleep "$VERIFY_DELAY_SECONDS"
  fi
done

if [[ $verified != true ]]; then
  reason="live-verify-failed: expected=$SHA observed=${observed_sha:-unreachable}"
  recorded="$(record_failed_attempt "$reason")"
  rollback_note="No release tag was minted. "
  if [[ -n $SERVING_SHA ]]; then
    rollback_note+="Roll back to previous verified SHA $SERVING_SHA (wrangler versions deploy) or fix forward from main."
  else
    rollback_note+="Verify active Worker deployment via 'wrangler deployments status', roll back if degraded, or fix forward from main."
  fi
  emit_error_json \
    "verify-failed" \
    "live-verify-failed" \
    "live endpoint $HEALTH_URL did not report target SHA $SHA" \
    "$observed_sha" \
    "$rollback_note" \
    "$recorded"
  exit 1
fi

# ---------------------------------------------------------------------------
# (d) Build fleet-release-evidence/v1 with live_verify.ok=true & call fleet
# ---------------------------------------------------------------------------
ev_path="${EVIDENCE_OUT:-${TMP_DIR}/evidence.json}"
python3 - "$ev_path" "$UNIT" "$SHA" "$BATCH" "$ARTIFACT_DIGEST" "$INPUT_HASH" \
  "$CHANNEL" "$ENV_NAME" "$HEALTH_URL" "$observed_sha" "$NOW_ISO" "$deploy_elapsed_s" \
  "$ACTOR" "$CHECK_NAME" "$CHECKS_FILE" "$RUN_ID" "$RUN_ATTEMPT" "$RUN_URL" <<'PY'
import json, sys

(
    out_path, unit, sha, batch, artifact_digest, input_hash,
    channel, env_name, health_url, observed_sha, now_iso, deploy_s,
    actor, check_name, checks_file, run_id, run_attempt, run_url,
) = sys.argv[1:]

if checks_file:
    with open(checks_file, encoding="utf-8") as fh:
        checks = json.load(fh)
    if not isinstance(checks, list) or not checks:
        raise SystemExit("delivery-worker-release: --checks-file must contain a non-empty JSON array")
else:
    check = {
        "name": check_name,
        "kind": "ci",
        "conclusion": "success",
        "head_sha": sha,
        "required": True,
    }
    if run_id:
        check["run_id"] = int(run_id)
    if run_url:
        check["run_url"] = run_url
    checks = [check]

evidence = {
    "schema": "fleet-release-evidence/v1",
    "unit": unit,
    "sha": sha,
    "batch": batch,
    "artifact_digest": artifact_digest,
    "artifact_kind": "worker-version",
    "reported_version": observed_sha,
    "checks": checks,
    "outcome": "success",
    "destination": {
        "class": "cloudflare-worker",
        "env": env_name,
        "channel": channel,
    },
    "live_verify": {
        "kind": "http-version",
        "url": health_url,
        "expect": "source_sha",
        "observed": observed_sha,
        "ok": True,
        "at": now_iso,
    },
    "timings": {
        "queue_s": 0.0,
        "build_s": 0.0,
        "test_s": 0.0,
        "deploy_s": float(deploy_s),
    },
    "actor": actor,
    "tool": "delivery-worker-release/v1",
    "at": now_iso,
}
if input_hash:
    evidence["input_hash"] = input_hash
if run_id:
    run_obj = {"id": int(run_id), "attempt": int(run_attempt)}
    if run_url:
        run_obj["url"] = run_url
    evidence["run"] = run_obj

with open(out_path, "w", encoding="utf-8") as fh:
    json.dump(evidence, fh, indent=2)
    fh.write("\n")
PY

fleet_args=(
  "$RELEASE_VERB"
  --unit "$UNIT"
  --sha "$SHA"
  --artifact "$ARTIFACT_DIGEST"
  --evidence "$ev_path"
  --ref "$REF_NAME"
  --class "$CHANGE_CLASS"
  --env "$ENV_NAME"
  --channel "$CHANNEL"
  --actor "$ACTOR"
  --format json
  --repo-dir "$REPO_DIR"
  --remote "$REMOTE"
  --enrollment "$UNITS_JSON"
)
[[ -n $INPUT_HASH ]] && fleet_args+=(--input-hash "$INPUT_HASH")
[[ -n $GH_REPO ]] && fleet_args+=(--repo "$GH_REPO")
[[ -n $LEDGER_REF ]] && fleet_args+=(--ledger-ref "$LEDGER_REF")
[[ $NO_GITHUB == true ]] && fleet_args+=(--no-github)
if [[ $RELEASE_VERB == "release" && $NO_LATEST == true ]]; then
  fleet_args+=(--no-latest)
fi

fleet_stdout="${TMP_DIR}/fleet.out"
fleet_status=0
"$FLEET_BIN" "${fleet_args[@]}" >"$fleet_stdout" || fleet_status=$?
if [[ $fleet_status -ne 0 ]]; then
  cat "$fleet_stdout"
  exit "$fleet_status"
fi

# Validate idempotent ReleaseResult JSON schema strictly.
payload="$(
  python3 - "$fleet_stdout" "$UNIT" "$WORKER_NAME" "$SHA" "$CHANNEL" "$HEALTH_URL" "$observed_sha" "$NOW_ISO" "$deployed_version_id" <<'PY'
import json, sys

fleet_path, unit, worker, sha, channel, url, observed, now_iso, version_id = sys.argv[1:]
with open(fleet_path, encoding="utf-8") as fh:
    res = json.load(fh)
if not isinstance(res, dict) or res.get("schema") != "fleet-release-result/v1":
    raise SystemExit("delivery-worker-release: fleet did not emit valid fleet-release-result/v1 JSON")
for field in ("noop", "dry_run", "tags_landed"):
    if not isinstance(res.get(field), bool):
        raise SystemExit(f"delivery-worker-release: ReleaseResult missing boolean '{field}'")
if res.get("sha") != sha:
    raise SystemExit(f"delivery-worker-release: ReleaseResult sha mismatch (expected {sha}, got {res.get('sha')})")

out = {
    "schema": "fleet-worker-delivery/v1",
    "status": "ok",
    "ok": True,
    "unit": unit,
    "worker": worker,
    "sha": sha,
    "channel": channel,
    "health_url": url,
    "version_id": version_id or None,
    "noop": res["noop"],
    "live_verify": {
        "kind": "http-version",
        "url": url,
        "expect": "source_sha",
        "observed": observed,
        "ok": True,
        "at": now_iso,
    },
    "release_result": res,
}
print(json.dumps(out, indent=2))
PY
)"

append_gh_output "status=ok"
append_gh_output "deployed_commit=$SHA"
if [[ -n $deployed_version_id ]]; then
  append_gh_output "version_id=$deployed_version_id"
fi
emit_json "$payload"
