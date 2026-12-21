#!/usr/bin/env bash
# delivery-binary-release.sh — Binary-only artifact release adapter (#28192).
#
# Publishes a verified artifact + `.sha256` sidecar to a GitHub Release with
# Fleet release attestation (`destination.class = "release-asset"`,
# `live_verify = null`). Performs NO installation!
#
# Sequence enforced:
#   1. Strict argument parsing (#3352) before any subprocess, network, or write.
#   2. Verify artifact bytes + `.sha256` sidecar (and optional --expected-sha256)
#      match verbatim (refuses mismatch, exit 3).
#   3. Production guard (refuses non-main ref or commit unreachable from
#      <remote>/main for channel=production, exit 3).
#   4. Invoke ALREADY-verified bootstrap Fleet binary (`fleet release` or
#      `fleet pre-release`) with destination.class="release-asset" and
#      live_verify=null.
#   5. Idempotently upload artifact + `.sha256` (NEVER clobbers an existing tag
#      asset with a different digest — refuses exit 3), then verify GitHub API
#      asset digest matches verbatim.
#
# Operator script argument contract (#3352):
#   Declares every option below and parses strictly before any subprocess,
#   network request, file write, or upload step. Unknown flags, --opt=value,
#   duplicate flags, missing/empty values, and stray positionals exit 2.
#   --dry-run is honored on every code path (no ledger mutation, no upload).
#
# Options:
#   --unit <id>                     (required) unit id in deploy/units.json
#   --sha <40-hex>                  (required) full commit SHA
#   --artifact-file <path>          (required) regular non-symlink artifact file
#   --sha256-file <path>            (required) regular non-symlink .sha256 file
#   --expected-sha256 <hex|sha256:> Optional extra digest pin to enforce
#   --asset-name <name>             GitHub asset filename (default: basename)
#   --channel <production|prerelease> (default: production)
#   --ref <branch>                  (default: main)
#   --env <env>                     (default: matches --channel)
#   --class <feature|fix>           (default: fix)
#   --units-json <path>             (default: deploy/units.json)
#   --repo <owner/name>             GitHub repo slug (required unless --no-github or --dry-run)
#   --repo-dir <dir>                (default: .)
#   --remote <name>                 (default: origin)
#   --ledger-ref <ref>              Optional ledger ref passed to fleet
#   --fleet-bin <path>              Already-verified bootstrap Fleet binary
#   --gh-bin <path>                 (default: gh)
#   --sha256-bin <path>             (default: sha256sum)
#   --input-hash <sha256:..>        Optional M1 input_hash digest
#   --checks-file <path>            Optional JSON array of EvidenceCheck objects
#   --check-name <name>             Default check name (default: binary-build-verify)
#   --run-id <uint>                 Optional CI run id (fallback: $GITHUB_RUN_ID)
#   --run-attempt <uint>            Optional CI run attempt (default: 1)
#   --run-url <url>                 Optional CI run URL
#   --actor <slug>                  Optional actor (fallback: $GITHUB_ACTOR)
#   --batch <id>                    Optional batch id (default: --sha)
#   --evidence-out <path>           Write fleet-release-evidence/v1 JSON here
#   --result-out <path>             Write fleet-binary-delivery/v1 JSON here
#   --github-output <path>          Append key=value outputs here
#   --no-github                     Skip GitHub Release upload/verify
#   --no-latest                     Pass --no-latest to fleet release (prod only)
#   --dry-run                       Validate locally and emit plan only
#   --now <iso8601>                 Override RFC 3339 UTC timestamp (tests)
#   -h, --help                      Show this help and exit 0
#
# Exit codes:
#   0  ok (or dry-run plan succeeded)
#   1  upload or GitHub API post-upload verification failure
#   2  usage / argument error
#   3  refused (digest mismatch, production guard, clobber conflict, fleet refusal)
#   4+ propagated fleet exit code

set -euo pipefail
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

usage_error() {
  printf 'delivery-binary-release: usage error: %s\n' "$1" >&2
  exit 2
}

UNIT=""
SHA=""
ARTIFACT_FILE=""
SHA256_FILE=""
EXPECTED_SHA256=""
ASSET_NAME=""
CHANNEL="production"
REF_NAME="main"
ENV_NAME=""
CHANGE_CLASS="fix"
UNITS_JSON="deploy/units.json"
GH_REPO=""
REPO_DIR="."
REMOTE="origin"
LEDGER_REF=""
FLEET_BIN="fleet"
GH_BIN="gh"
SHA256_BIN="sha256sum"
INPUT_HASH=""
CHECKS_FILE=""
CHECK_NAME="binary-build-verify"
RUN_ID="${GITHUB_RUN_ID:-}"
RUN_ATTEMPT="${GITHUB_RUN_ATTEMPT:-1}"
RUN_URL=""
ACTOR="${GITHUB_ACTOR:-fleet-release-bot}"
BATCH=""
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
    sed -n '2,66p' "$0" | sed 's/^# \{0,1\}//'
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
  --unit | --sha | --artifact-file | --sha256-file | --expected-sha256 | \
    --asset-name | --channel | --ref | --env | --class | --units-json | \
    --repo | --repo-dir | --remote | --ledger-ref | --fleet-bin | --gh-bin | \
    --sha256-bin | --input-hash | --checks-file | --check-name | --run-id | \
    --run-attempt | --run-url | --actor | --batch | --evidence-out | \
    --result-out | --github-output | --now)
    mark_seen "$opt"
    if (($# < 2)) || [[ -z $2 ]]; then
      usage_error "$opt requires a non-empty value"
    fi
    val="$2"
    case "$opt" in
    --unit) UNIT="$val" ;;
    --sha) SHA="$val" ;;
    --artifact-file) ARTIFACT_FILE="$val" ;;
    --sha256-file) SHA256_FILE="$val" ;;
    --expected-sha256) EXPECTED_SHA256="$val" ;;
    --asset-name) ASSET_NAME="$val" ;;
    --channel) CHANNEL="$val" ;;
    --ref) REF_NAME="$val" ;;
    --env) ENV_NAME="$val" ;;
    --class) CHANGE_CLASS="$val" ;;
    --units-json) UNITS_JSON="$val" ;;
    --repo) GH_REPO="$val" ;;
    --repo-dir) REPO_DIR="$val" ;;
    --remote) REMOTE="$val" ;;
    --ledger-ref) LEDGER_REF="$val" ;;
    --fleet-bin) FLEET_BIN="$val" ;;
    --gh-bin) GH_BIN="$val" ;;
    --sha256-bin) SHA256_BIN="$val" ;;
    --input-hash) INPUT_HASH="$val" ;;
    --checks-file) CHECKS_FILE="$val" ;;
    --check-name) CHECK_NAME="$val" ;;
    --run-id) RUN_ID="$val" ;;
    --run-attempt) RUN_ATTEMPT="$val" ;;
    --run-url) RUN_URL="$val" ;;
    --actor) ACTOR="$val" ;;
    --batch) BATCH="$val" ;;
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

# Strict validation before any subprocess, network, or file write.
[[ -n ${SEEN[--unit]:-} ]] || usage_error "missing required --unit"
[[ -n ${SEEN[--sha]:-} ]] || usage_error "missing required --sha"
[[ -n "${SEEN["--artifact-file"]:-}" ]] || usage_error "missing required --artifact-file"
[[ -n "${SEEN["--sha256-file"]:-}" ]] || usage_error "missing required --sha256-file"
[[ $UNIT =~ ^[a-z0-9][a-z0-9._-]{0,62}$ ]] || usage_error "invalid --unit: $UNIT"
[[ $SHA =~ ^[0-9a-f]{40}$ ]] || usage_error "--sha must be a 40-char lowercase hex commit SHA"
[[ $CHANNEL == "production" || $CHANNEL == "prerelease" ]] || usage_error "--channel must be production|prerelease"
[[ $CHANGE_CLASS == "feature" || $CHANGE_CLASS == "fix" ]] || usage_error "--class must be feature|fix"
if [[ $CHANNEL == "prerelease" && $NO_LATEST == true ]]; then
  usage_error "--no-latest is not valid with --channel prerelease"
fi
[[ -f $ARTIFACT_FILE && ! -L $ARTIFACT_FILE && -r $ARTIFACT_FILE ]] || usage_error "--artifact-file must be a readable regular non-symlink file: $ARTIFACT_FILE"
[[ -f $SHA256_FILE && ! -L $SHA256_FILE && -r $SHA256_FILE ]] || usage_error "--sha256-file must be a readable regular non-symlink file: $SHA256_FILE"

if [[ -n $EXPECTED_SHA256 ]]; then
  expected_hex="${EXPECTED_SHA256#sha256:}"
  if [[ ! $expected_hex =~ ^[0-9a-f]{64}$ ]]; then
    usage_error "--expected-sha256 must be 64 lowercase hex chars (with optional sha256: prefix)"
  fi
else
  expected_hex=""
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
[[ $REMOTE =~ ^[A-Za-z0-9][A-Za-z0-9._/-]*$ && $REMOTE != *".."* ]] || usage_error "invalid --remote: $REMOTE"
if [[ -n $GH_REPO && ! $GH_REPO =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]]; then
  usage_error "invalid --repo (expected owner/name): $GH_REPO"
fi
if [[ $NO_GITHUB == false && $DRY_RUN == false && -z $GH_REPO ]]; then
  usage_error "--repo is required unless --no-github or --dry-run is set"
fi
[[ -d $REPO_DIR ]] || usage_error "--repo-dir does not exist or is not a directory: $REPO_DIR"
[[ -f $UNITS_JSON && -r $UNITS_JSON ]] || usage_error "--units-json is not a readable regular file: $UNITS_JSON"
if [[ -n $CHECKS_FILE && (! -f $CHECKS_FILE || -L $CHECKS_FILE) ]]; then
  usage_error "--checks-file must be a regular non-symlink file: $CHECKS_FILE"
fi

[[ -n $ASSET_NAME ]] || ASSET_NAME="$(basename -- "$ARTIFACT_FILE")"
[[ $ASSET_NAME =~ ^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$ ]] || usage_error "invalid --asset-name: $ASSET_NAME"
[[ -n $ENV_NAME ]] || ENV_NAME="$CHANNEL"
[[ -n $BATCH ]] || BATCH="$SHA"
[[ -n $NOW_ISO ]] || NOW_ISO="$(date -u +%Y-%m-%dT%H:%M:%SZ)"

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

emit_json() {
  local payload="$1"
  if [[ -n $RESULT_OUT ]]; then
    printf '%s\n' "$payload" >"$RESULT_OUT"
  fi
  printf '%s\n' "$payload"
}

emit_refusal() {
  local code="$1" detail="$2" digest="${3:-}" tag="${4:-}"
  local payload
  payload="$(
    python3 - "$code" "$UNIT" "$SHA" "$CHANNEL" "$ASSET_NAME" "$detail" "$digest" "$tag" <<'PY'
import json, sys
code, unit, sha, channel, asset, detail, digest, tag = sys.argv[1:]
print(json.dumps({
    "schema": "fleet-binary-delivery/v1",
    "status": "refused",
    "ok": False,
    "code": code,
    "unit": unit,
    "sha": sha,
    "channel": channel,
    "asset_name": asset,
    "artifact_digest": digest or None,
    "tag": tag or None,
    "detail": detail,
    "install_performed": False,
}, indent=2))
PY
  )"
  emit_json "$payload"
}

# ---------------------------------------------------------------------------
# 1. Verify artifact digest + .sha256 sidecar (exit 3 on mismatch)
# ---------------------------------------------------------------------------
actual_raw="$("$SHA256_BIN" "$ARTIFACT_FILE" | awk '{print $1}')"
actual_hex="${actual_raw,,}"
if [[ ! $actual_hex =~ ^[0-9a-f]{64}$ ]]; then
  emit_refusal "digest-unreadable" "failed to compute SHA-256 of $ARTIFACT_FILE"
  exit 3
fi

sidecar_parse="$(
  python3 - "$SHA256_FILE" <<'PY'
import re, sys
with open(sys.argv[1], encoding="utf-8", errors="replace") as fh:
    lines = [ln.strip() for ln in fh.read().splitlines() if ln.strip()]
if len(lines) != 1:
    print("INVALID:expected exactly 1 non-empty line in .sha256 sidecar")
    sys.exit(0)
m = re.match(r"^(?:sha256:)?([0-9a-fA-F]{64})(?:\s+\*?(.+))?$", lines[0])
if not m:
    print("INVALID:malformed .sha256 sidecar entry")
    sys.exit(0)
print(f"OK:{m.group(1).lower()}")
PY
)"
if [[ $sidecar_parse != OK:* ]]; then
  emit_refusal "digest-mismatch" "${sidecar_parse#INVALID:}" "sha256:${actual_hex}"
  exit 3
fi
sidecar_hex="${sidecar_parse#OK:}"

if [[ $actual_hex != "$sidecar_hex" ]]; then
  emit_refusal \
    "digest-mismatch" \
    "artifact digest sha256:${actual_hex} does not match sidecar sha256:${sidecar_hex}" \
    "sha256:${actual_hex}"
  exit 3
fi
if [[ -n $expected_hex && $actual_hex != "$expected_hex" ]]; then
  emit_refusal \
    "digest-mismatch" \
    "artifact digest sha256:${actual_hex} does not match --expected-sha256 sha256:${expected_hex}" \
    "sha256:${actual_hex}"
  exit 3
fi
ARTIFACT_DIGEST="sha256:${actual_hex}"

# ---------------------------------------------------------------------------
# 2. Production guard (refuses non-main ref / unreachable commit)
# ---------------------------------------------------------------------------
if [[ $CHANNEL == "production" ]]; then
  if [[ $REF_NAME != "main" ]]; then
    emit_refusal "not-on-main" "production channel requires --ref main (got '$REF_NAME')" "$ARTIFACT_DIGEST"
    exit 3
  fi
  if ! git -C "$REPO_DIR" rev-parse --verify "${REMOTE}/main^{commit}" >/dev/null 2>&1; then
    emit_refusal "not-on-main-unprovable" "cannot resolve ${REMOTE}/main in $REPO_DIR" "$ARTIFACT_DIGEST"
    exit 3
  fi
  if ! git -C "$REPO_DIR" merge-base --is-ancestor "$SHA" "${REMOTE}/main" >/dev/null 2>&1; then
    emit_refusal "not-on-main" "commit $SHA is not reachable from ${REMOTE}/main" "$ARTIFACT_DIGEST"
    exit 3
  fi
fi

RELEASE_VERB="release"
[[ $CHANNEL == "prerelease" ]] && RELEASE_VERB="pre-release"

if [[ $DRY_RUN == true ]]; then
  payload="$(
    python3 - "$UNIT" "$SHA" "$ASSET_NAME" "$ARTIFACT_DIGEST" "$CHANNEL" "$ENV_NAME" "$RELEASE_VERB" <<'PY'
import json, sys
unit, sha, asset, digest, channel, env, verb = sys.argv[1:]
print(json.dumps({
    "schema": "fleet-binary-delivery/v1",
    "status": "dry-run",
    "ok": True,
    "unit": unit,
    "sha": sha,
    "asset_name": asset,
    "artifact_digest": digest,
    "channel": channel,
    "env": env,
    "would_release_verb": verb,
    "would_upload": True,
    "install_performed": False,
}, indent=2))
PY
  )"
  emit_json "$payload"
  exit 0
fi

TMP_DIR="$(mktemp -d)" || {
  echo "delivery-binary-release: mktemp failed" >&2
  exit 1
}
trap 'rm -rf "$TMP_DIR"' EXIT

# ---------------------------------------------------------------------------
# 3. Build fleet-release-evidence/v1 (destination.class=release-asset, live_verify=null)
# ---------------------------------------------------------------------------
ev_path="${EVIDENCE_OUT:-${TMP_DIR}/evidence.json}"
python3 - "$ev_path" "$UNIT" "$SHA" "$BATCH" "$ARTIFACT_DIGEST" "$INPUT_HASH" \
  "$CHANNEL" "$ENV_NAME" "$NOW_ISO" "$ACTOR" "$CHECK_NAME" "$CHECKS_FILE" \
  "$RUN_ID" "$RUN_ATTEMPT" "$RUN_URL" <<'PY'
import json, sys

(
    out_path, unit, sha, batch, artifact_digest, input_hash,
    channel, env_name, now_iso, actor, check_name, checks_file,
    run_id, run_attempt, run_url,
) = sys.argv[1:]

if checks_file:
    with open(checks_file, encoding="utf-8") as fh:
        checks = json.load(fh)
    if not isinstance(checks, list) or not checks:
        raise SystemExit("delivery-binary-release: --checks-file must contain a non-empty JSON array")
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
    "artifact_kind": "release-asset",
    "checks": checks,
    "outcome": "success",
    "destination": {
        "class": "release-asset",
        "env": env_name,
        "channel": channel,
    },
    "live_verify": None,
    "timings": {
        "queue_s": 0.0,
        "build_s": 0.0,
        "test_s": 0.0,
        "deploy_s": 0.0,
    },
    "actor": actor,
    "tool": "delivery-binary-release/v1",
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

tag="$(
  python3 - "$fleet_stdout" "$UNIT" "$SHA" <<'PY'
import json, sys
path, unit, sha = sys.argv[1:]
with open(path, encoding="utf-8") as fh:
    res = json.load(fh)
if not isinstance(res, dict) or res.get("schema") != "fleet-release-result/v1":
    raise SystemExit("delivery-binary-release: fleet did not emit valid fleet-release-result/v1 JSON")
if res.get("sha") != sha:
    raise SystemExit(f"delivery-binary-release: ReleaseResult sha mismatch (expected {sha}, got {res.get('sha')})")
tag = (
    (res.get("unit_tags") or {}).get(unit)
    or (res.get("prerelease_tags") or {}).get(unit)
    or res.get("repo_tag")
    or ""
)
if not tag:
    raise SystemExit(f"delivery-binary-release: ReleaseResult contains no tag for unit '{unit}'")
print(tag)
PY
)"

# ---------------------------------------------------------------------------
# 4. Idempotent upload + verbatim GitHub API digest verification (no clobber)
# ---------------------------------------------------------------------------
upload_action="skipped-no-github"
verified_api_digest=""

if [[ $NO_GITHUB == false ]]; then
  rel_json="${TMP_DIR}/release.json"
  if ! "$GH_BIN" api "repos/${GH_REPO}/releases/tags/${tag}" >"$rel_json" 2>/dev/null; then
    create_args=(release create "$tag" --repo "$GH_REPO" --title "$tag" --notes "Verified binary-only release for ${UNIT} at ${SHA} (${ARTIFACT_DIGEST}).")
    [[ $CHANNEL == "prerelease" ]] && create_args+=(--prerelease)
    if ! "$GH_BIN" "${create_args[@]}" >/dev/null 2>&1; then
      echo "delivery-binary-release: failed to create GitHub Release for tag $tag" >&2
      exit 1
    fi
    if ! "$GH_BIN" api "repos/${GH_REPO}/releases/tags/${tag}" >"$rel_json" 2>/dev/null; then
      echo "delivery-binary-release: failed to fetch newly created release $tag" >&2
      exit 1
    fi
  fi

  asset_check="$(
    python3 - "$rel_json" "$ASSET_NAME" "$ARTIFACT_DIGEST" <<'PY'
import json, sys
path, asset_name, expected = sys.argv[1:]
with open(path, encoding="utf-8") as fh:
    rel = json.load(fh)
assets = rel.get("assets") or []
found_asset = next((a for a in assets if a.get("name") == asset_name), None)
found_sha = next((a for a in assets if a.get("name") == f"{asset_name}.sha256"), None)
if found_asset is None:
    print("ABSENT")
else:
    dig = found_asset.get("digest") or ""
    if dig == expected:
        has_sidecar = "YES" if found_sha is not None else "NO"
        print(f"MATCH:{has_sidecar}:{dig}")
    else:
        print(f"CONFLICT:{dig}")
PY
  )"

  case "$asset_check" in
  CONFLICT:*)
    existing_dig="${asset_check#CONFLICT:}"
    emit_refusal \
      "asset-digest-conflict" \
      "existing release asset '$ASSET_NAME' on tag '$tag' has digest '${existing_dig:-missing}', refusing to clobber with '$ARTIFACT_DIGEST'" \
      "$ARTIFACT_DIGEST" \
      "$tag"
    exit 3
    ;;
  MATCH:YES:*)
    upload_action="already-present"
    ;;
  MATCH:NO:*)
    stage_sha="${TMP_DIR}/${ASSET_NAME}.sha256"
    printf '%s  %s\n' "$actual_hex" "$ASSET_NAME" >"$stage_sha"
    if ! "$GH_BIN" release upload "$tag" "$stage_sha" --repo "$GH_REPO" >/dev/null 2>&1; then
      echo "delivery-binary-release: failed to upload sidecar ${ASSET_NAME}.sha256 to $tag" >&2
      exit 1
    fi
    upload_action="uploaded-sidecar"
    ;;
  ABSENT)
    stage_art="${TMP_DIR}/${ASSET_NAME}"
    stage_sha="${TMP_DIR}/${ASSET_NAME}.sha256"
    cp -- "$ARTIFACT_FILE" "$stage_art"
    printf '%s  %s\n' "$actual_hex" "$ASSET_NAME" >"$stage_sha"
    if ! "$GH_BIN" release upload "$tag" "$stage_art" "$stage_sha" --repo "$GH_REPO" >/dev/null 2>&1; then
      echo "delivery-binary-release: failed to upload $ASSET_NAME and sidecar to $tag" >&2
      exit 1
    fi
    upload_action="uploaded"
    ;;
  esac

  # Re-fetch release metadata and verify verbatim API digest.
  rel_verify="${TMP_DIR}/release-verify.json"
  if ! "$GH_BIN" api "repos/${GH_REPO}/releases/tags/${tag}" >"$rel_verify" 2>/dev/null; then
    echo "delivery-binary-release: post-upload release metadata lookup failed for $tag" >&2
    exit 1
  fi
  verified_api_digest="$(
    python3 - "$rel_verify" "$ASSET_NAME" "$ARTIFACT_DIGEST" <<'PY'
import json, sys
path, asset_name, expected = sys.argv[1:]
with open(path, encoding="utf-8") as fh:
    rel = json.load(fh)
assets = rel.get("assets") or []
found_asset = next((a for a in assets if a.get("name") == asset_name), None)
if found_asset is None:
    print("FAIL:asset missing after upload")
    sys.exit(0)
dig = found_asset.get("digest") or ""
if dig != expected:
    print(f"FAIL:api digest '{dig}' != expected '{expected}'")
    sys.exit(0)
print(f"OK:{dig}")
PY
  )"
  if [[ $verified_api_digest != OK:* ]]; then
    echo "delivery-binary-release: ${verified_api_digest#FAIL:}" >&2
    exit 1
  fi
  verified_api_digest="${verified_api_digest#OK:}"
fi

payload="$(
  python3 - "$fleet_stdout" "$UNIT" "$SHA" "$tag" "$ASSET_NAME" "$ARTIFACT_DIGEST" "$verified_api_digest" "$upload_action" <<'PY'
import json, sys
fleet_path, unit, sha, tag, asset, digest, api_dig, action = sys.argv[1:]
with open(fleet_path, encoding="utf-8") as fh:
    res = json.load(fh)
print(json.dumps({
    "schema": "fleet-binary-delivery/v1",
    "status": "ok",
    "ok": True,
    "unit": unit,
    "sha": sha,
    "tag": tag,
    "asset_name": asset,
    "artifact_digest": digest,
    "asset_api_digest": api_dig or None,
    "upload_action": action,
    "install_performed": False,
    "release_result": res,
}, indent=2))
PY
)"

if [[ -n $GITHUB_OUTPUT_FILE ]]; then
  {
    printf 'status=ok\n'
    printf 'tag=%s\n' "$tag"
    printf 'artifact_digest=%s\n' "$ARTIFACT_DIGEST"
    printf 'upload_action=%s\n' "$upload_action"
  } >>"$GITHUB_OUTPUT_FILE"
fi
emit_json "$payload"
