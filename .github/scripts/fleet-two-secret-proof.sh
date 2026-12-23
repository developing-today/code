#!/usr/bin/env bash
# fleet-two-secret-proof.sh — Clean-room proof that Fleet bootstrap and App
# token minting work with ONLY BWS_ACCESS_TOKEN and OP_SERVICE_ACCOUNT_TOKEN.
#
# Command-line contract (#3352):
#   Declares the entire command line below and parses strictly before any
#   subprocess, network call, or file write. Unknown flags, duplicate flags,
#   missing/empty values, or stray positionals exit 2.
#
# Options:
#   --repo <owner/name>         Default: developing-today/code
#   --fleet-tag <tag>           Optional pinned release tag (default: latest verified)
#   --asset-name <name>         Default: fleet-x86_64-linux-musl
#   --expected-sha256 <64-hex>  Optional extra SHA-256 pin to enforce
#   --api-base <url>            Default: https://api.github.com
#   --out-json <path>           Write fleet-two-secret-proof/v1 JSON result
#   --step-summary <path>       Append markdown summary
#   --github-output <path>      Append key=value outputs
#   --work-dir <dir>            Optional working directory (default: mktemp -d)
#   --curl-bin <path>           Default: curl
#   --sha256-bin <path>         Default: sha256sum
#   --bws-bin <path>            Default: bws
#   --op-bin <path>             Default: op
#   --now <iso8601>             Override timestamp (deterministic testing)
#   -h, --help                  Show this help and exit 0
#
# Exit codes:
#   0  proof passed (status="pass", ok=true) OR missing bootstrap secrets
#      detected cleanly (status="blocked-hands", ok=false; NEVER false-passes)
#   1  verification failure (tampered SHA-256, bws/op failure, Fleet App token
#      failure, or read-only/secrets boundary violation)
#   2  usage / argument error
set -euo pipefail

usage() {
  sed -n '2,28p' "$0" | sed 's/^# \{0,1\}//' >&2
}

fail_usage() {
  printf 'fleet-two-secret-proof: usage error: %s\n' "$1" >&2
  exit 2
}

REPO="developing-today/code"
FLEET_TAG=""
ASSET_NAME="fleet-x86_64-linux-musl"
EXPECTED_SHA256=""
API_BASE="https://api.github.com"
OUT_JSON=""
STEP_SUMMARY_FILE=""
GITHUB_OUTPUT_FILE=""
WORK_DIR=""
CURL_BIN="curl"
SHA256_BIN="sha256sum"
BWS_BIN="bws"
OP_BIN="op"
NOW_ISO=""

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
  -h | --help)
    sed -n '2,28p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
    ;;
  --repo)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    REPO="$2"
    shift 2
    ;;
  --fleet-tag)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    FLEET_TAG="$2"
    shift 2
    ;;
  --asset-name)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    ASSET_NAME="$2"
    shift 2
    ;;
  --expected-sha256)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    EXPECTED_SHA256="$2"
    shift 2
    ;;
  --api-base)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    API_BASE="$2"
    shift 2
    ;;
  --out-json)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    OUT_JSON="$2"
    shift 2
    ;;
  --step-summary)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    STEP_SUMMARY_FILE="$2"
    shift 2
    ;;
  --github-output)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    GITHUB_OUTPUT_FILE="$2"
    shift 2
    ;;
  --work-dir)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    WORK_DIR="$2"
    shift 2
    ;;
  --curl-bin)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    CURL_BIN="$2"
    shift 2
    ;;
  --sha256-bin)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    SHA256_BIN="$2"
    shift 2
    ;;
  --bws-bin)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    BWS_BIN="$2"
    shift 2
    ;;
  --op-bin)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    OP_BIN="$2"
    shift 2
    ;;
  --now)
    require_val "$arg" "${2-}" "$(($# >= 2))"
    NOW_ISO="$2"
    shift 2
    ;;
  --*=*)
    fail_usage "use '--option value' form (got $arg)"
    ;;
  *)
    fail_usage "unexpected argument: $arg"
    ;;
  esac
done

# Strict post-parse validation before any subprocess/network/file write.
if ! [[ $REPO =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]]; then
  fail_usage "invalid --repo (expected owner/name): $REPO"
fi
if [[ -n $EXPECTED_SHA256 ]] && ! [[ $EXPECTED_SHA256 =~ ^[0-9a-fA-F]{64}$ ]]; then
  fail_usage "--expected-sha256 must be 64 hex chars"
fi
EXPECTED_SHA256="${EXPECTED_SHA256,,}"
API_BASE="${API_BASE%/}"

if [[ -z $NOW_ISO ]]; then
  NOW_ISO="$(date -u '+%Y-%m-%dT%H:%M:%SZ')"
fi

CLEANUP_WORK=0
if [[ -z $WORK_DIR ]]; then
  WORK_DIR="$(mktemp -d)" || WORK_DIR=""
  if [[ -z $WORK_DIR || ! -d $WORK_DIR ]]; then
    echo "fleet-two-secret-proof: failed to create temp work directory" >&2
    exit 1
  fi
  CLEANUP_WORK=1
else
  mkdir -p "$WORK_DIR"
fi
cleanup() {
  if [[ $CLEANUP_WORK -eq 1 ]]; then
    rm -rf "$WORK_DIR"
  fi
}
trap cleanup EXIT

CLEAN_HOME="$WORK_DIR/clean-home"
CLEAN_TMP="$WORK_DIR/clean-tmp"
DL_DIR="$WORK_DIR/dl"
mkdir -p "$CLEAN_HOME" "$CLEAN_TMP" "$DL_DIR"
CLEAN_PATH="${PATH:-/usr/local/bin:/usr/bin:/bin}"
if [[ $BWS_BIN == */* ]]; then
  CLEAN_PATH="$(dirname -- "$BWS_BIN"):${CLEAN_PATH}"
fi
if [[ $OP_BIN == */* ]]; then
  CLEAN_PATH="$(dirname -- "$OP_BIN"):${CLEAN_PATH}"
fi

# Helper: emit JSON to stdout, --out-json, --github-output, and --step-summary.
emit_result() {
  local json="$1"
  if [[ -n $OUT_JSON ]]; then
    mkdir -p "$(dirname "$OUT_JSON")"
    printf '%s\n' "$json" >"$OUT_JSON"
  fi
  if [[ -n $GITHUB_OUTPUT_FILE ]]; then
    mkdir -p "$(dirname "$GITHUB_OUTPUT_FILE")"
    local status ok
    status="$(JSON_IN="$json" python3 -c 'import json, os; print(json.loads(os.environ["JSON_IN"])["status"])')"
    ok="$(JSON_IN="$json" python3 -c 'import json, os; print("true" if json.loads(os.environ["JSON_IN"])["ok"] else "false")')"
    {
      printf 'status=%s\n' "$status"
      printf 'ok=%s\n' "$ok"
    } >>"$GITHUB_OUTPUT_FILE"
  fi
  if [[ -n $STEP_SUMMARY_FILE ]]; then
    mkdir -p "$(dirname "$STEP_SUMMARY_FILE")"
    JSON_IN="$json" REPO="$REPO" python3 - <<'PY' >>"$STEP_SUMMARY_FILE"
import json, os
doc = json.loads(os.environ["JSON_IN"])
lines = [
    "### Clean-room two-secret bootstrap proof",
    "",
    "| Check | Result |",
    "| --- | --- |",
    f"| Overall status | `{doc['status']}` (`ok={str(doc['ok']).lower()}`) |",
    f"| Anonymous download | `ok={str(doc['anonymous_download']['ok']).lower()}` (`{doc['anonymous_download'].get('tag', '')}`) |",
    f"| BWS_ACCESS_TOKEN | `{doc['secrets']['BWS_ACCESS_TOKEN']}` |",
    f"| OP_SERVICE_ACCOUNT_TOKEN | `{doc['secrets']['OP_SERVICE_ACCOUNT_TOKEN']}` |",
]
if doc.get("bws") is not None:
    lines.append(f"| bws secret list | `ok={str(doc['bws']['ok']).lower()}` (count={doc['bws'].get('secret_count', 0)}) |")
if doc.get("op") is not None:
    lines.append(f"| op whoami | `ok={str(doc['op']['ok']).lower()}` |")
if doc.get("fleet_app") is not None:
    fa = doc["fleet_app"]
    lines.append(f"| Fleet App token (`{fa.get('order', '')}`) | `releases_read_ok={str(fa.get('releases_read_ok', False)).lower()}`, `secrets_boundary_denied={str(fa.get('secrets_boundary_denied', False)).lower()}` |")
if doc.get("remediation"):
    lines.append("")
    lines.append("**Operator action required (paste values on stdin, never argv):**")
    lines.append("")
    lines.append("```bash")
    lines.extend(doc["remediation"])
    lines.append("```")
lines.append("")
print("\n".join(lines))
PY
  fi
  printf '%s\n' "$json"
}

fail_proof() {
  local reason="$1"
  local tag="${2:-}"
  local actual_sha="${3:-}"
  printf 'fleet-two-secret-proof: FAILED: %s\n' "$reason" >&2
  local json
  json="$(
    REPO="$REPO" REASON="$reason" TAG="$tag" SHA="$actual_sha" \
      NOW_ISO="$NOW_ISO" BWS_STATE="$BWS_STATE" OP_STATE="$OP_STATE" \
      python3 - <<'PY'
import json, os
print(json.dumps({
    "schema": "fleet-two-secret-proof/v1",
    "status": "fail",
    "ok": False,
    "error": os.environ["REASON"],
    "repo": os.environ["REPO"],
    "anonymous_download": {
        "ok": False,
        "tag": os.environ["TAG"],
        "sha256": os.environ["SHA"],
    },
    "secrets": {
        "BWS_ACCESS_TOKEN": os.environ["BWS_STATE"],
        "OP_SERVICE_ACCOUNT_TOKEN": os.environ["OP_STATE"],
    },
    "verified_at": os.environ["NOW_ISO"],
}, indent=2, sort_keys=True))
PY
  )"
  emit_result "$json" >/dev/null
  exit 1
}

# Detect secret presence WITHOUT printing, logging, or placing values on argv.
BWS_STATE="missing"
OP_STATE="missing"
if [[ -n ${BWS_ACCESS_TOKEN:-} ]]; then
  if LC_ALL=C _V="$BWS_ACCESS_TOKEN" bash -c '[[ $_V =~ ^[!-~]+$ ]]'; then
    BWS_STATE="present"
  else
    BWS_STATE="invalid"
  fi
fi
if [[ -n ${OP_SERVICE_ACCOUNT_TOKEN:-} ]]; then
  if LC_ALL=C _V="$OP_SERVICE_ACCOUNT_TOKEN" bash -c '[[ $_V =~ ^[!-~]+$ ]]'; then
    OP_STATE="present"
  else
    OP_STATE="invalid"
  fi
fi

# ---------------------------------------------------------------------------
# Step 1: Anonymous download + SHA-256 verification of Fleet binary (zero token)
# ---------------------------------------------------------------------------
SIDECAR_NAME="${ASSET_NAME}.sha256"
anon_curl() {
  env -i PATH="$CLEAN_PATH" HOME="$CLEAN_HOME" TMPDIR="$CLEAN_TMP" LC_ALL=C \
    "$CURL_BIN" -fsSL "$@"
}

if [[ -n $FLEET_TAG ]]; then
  rel_meta_json="$(anon_curl "${API_BASE}/repos/${REPO}/releases/tags/${FLEET_TAG}")" ||
    fail_proof "anonymous release lookup failed for tag ${FLEET_TAG}" "$FLEET_TAG"
  RESOLVED_TAG="$FLEET_TAG"
else
  releases_file="${CLEAN_TMP}/releases.json"
  anon_curl "${API_BASE}/repos/${REPO}/releases?per_page=100" >"$releases_file" ||
    fail_proof "anonymous release list lookup failed for ${REPO}"
  RESOLVED_TAG="$(
    RELEASES_FILE="$releases_file" ASSET_NAME="$ASSET_NAME" SIDECAR_NAME="$SIDECAR_NAME" \
      python3 - <<'PY'
import json, os, sys
with open(os.environ["RELEASES_FILE"], "r", encoding="utf-8") as fh:
    items = json.load(fh)
asset = os.environ["ASSET_NAME"]
sidecar = os.environ["SIDECAR_NAME"]
semver, static = [], []
for rel in items:
    if not isinstance(rel, dict) or rel.get("draft"):
        continue
    tag = str(rel.get("tag_name", ""))
    names = {a.get("name") for a in rel.get("assets", []) if isinstance(a, dict) and a.get("state", "uploaded") == "uploaded"}
    if asset not in names or sidecar not in names:
        continue
    pub = str(rel.get("published_at") or rel.get("created_at") or "")
    if tag.startswith("fleet/v"):
        semver.append((pub, tag))
    elif tag.startswith("fleet-static-"):
        static.append((pub, tag))
if semver:
    semver.sort(reverse=True)
    print(semver[0][1])
elif static:
    static.sort(reverse=True)
    print(static[0][1])
else:
    sys.exit(1)
PY
  )" || fail_proof "no non-draft release with ${ASSET_NAME} and ${SIDECAR_NAME} found in ${REPO}"
  rel_meta_file="${CLEAN_TMP}/release-meta.json"
  anon_curl "${API_BASE}/repos/${REPO}/releases/tags/${RESOLVED_TAG}" >"$rel_meta_file" ||
    fail_proof "anonymous release lookup failed for tag ${RESOLVED_TAG}" "$RESOLVED_TAG"
fi

if [[ -z ${rel_meta_file:-} ]]; then
  rel_meta_file="${CLEAN_TMP}/release-meta.json"
  printf '%s' "${rel_meta_json:-}" >"$rel_meta_file"
fi

parsed_meta="$(
  REL_FILE="$rel_meta_file" ASSET_NAME="$ASSET_NAME" SIDECAR_NAME="$SIDECAR_NAME" \
    python3 - <<'PY'
import json, os, sys
with open(os.environ["REL_FILE"], "r", encoding="utf-8") as fh:
    data = json.load(fh)
if data.get("draft"):
    print("DRAFT", file=sys.stderr)
    sys.exit(1)
assets = {a.get("name"): a for a in data.get("assets", []) if isinstance(a, dict)}
ba = assets.get(os.environ["ASSET_NAME"])
sa = assets.get(os.environ["SIDECAR_NAME"])
if not ba or not sa:
    print("MISSING_ASSETS", file=sys.stderr)
    sys.exit(1)
digest = ba.get("digest") or ""
if digest.startswith("sha256:"):
    digest = digest[len("sha256:"):].lower()
print(ba.get("browser_download_url", ""))
print(sa.get("browser_download_url", ""))
print(digest)
PY
)" || fail_proof "release ${RESOLVED_TAG} is a draft or missing ${ASSET_NAME}/${SIDECAR_NAME}" "$RESOLVED_TAG"

BIN_URL="$(printf '%s\n' "$parsed_meta" | sed -n '1p')"
SIDE_URL="$(printf '%s\n' "$parsed_meta" | sed -n '2p')"
API_DIGEST="$(printf '%s\n' "$parsed_meta" | sed -n '3p')"

[[ -n $BIN_URL && -n $SIDE_URL ]] || fail_proof "release ${RESOLVED_TAG} missing download URLs" "$RESOLVED_TAG"

FLEET_BIN="$DL_DIR/$ASSET_NAME"
SIDECAR_FILE="$DL_DIR/$SIDECAR_NAME"
anon_curl -o "$FLEET_BIN" "$BIN_URL" || fail_proof "anonymous download failed for ${ASSET_NAME}" "$RESOLVED_TAG"
anon_curl -o "$SIDECAR_FILE" "$SIDE_URL" || fail_proof "anonymous download failed for ${SIDECAR_NAME}" "$RESOLVED_TAG"

SIDECAR_SHA="$(awk '{print $1; exit}' "$SIDECAR_FILE")"
SIDECAR_SHA="${SIDECAR_SHA,,}"
ACTUAL_SHA="$("$SHA256_BIN" "$FLEET_BIN" | awk '{print $1}')"
ACTUAL_SHA="${ACTUAL_SHA,,}"

if ! [[ $SIDECAR_SHA =~ ^[0-9a-f]{64}$ ]]; then
  fail_proof "invalid sidecar sha256 format for ${RESOLVED_TAG}" "$RESOLVED_TAG" "$ACTUAL_SHA"
fi
if ! [[ $ACTUAL_SHA =~ ^[0-9a-f]{64}$ ]]; then
  fail_proof "invalid computed sha256 for ${RESOLVED_TAG}" "$RESOLVED_TAG"
fi
if [[ $ACTUAL_SHA != "$SIDECAR_SHA" ]]; then
  fail_proof "sha256 mismatch against sidecar for ${RESOLVED_TAG}: expected ${SIDECAR_SHA}, got ${ACTUAL_SHA}" "$RESOLVED_TAG" "$ACTUAL_SHA"
fi
if [[ -n $API_DIGEST && $ACTUAL_SHA != "$API_DIGEST" ]]; then
  fail_proof "sha256 mismatch against GitHub API digest for ${RESOLVED_TAG}: expected ${API_DIGEST}, got ${ACTUAL_SHA}" "$RESOLVED_TAG" "$ACTUAL_SHA"
fi
if [[ -n $EXPECTED_SHA256 && $ACTUAL_SHA != "$EXPECTED_SHA256" ]]; then
  fail_proof "sha256 mismatch against --expected-sha256 pin for ${RESOLVED_TAG}: expected ${EXPECTED_SHA256}, got ${ACTUAL_SHA}" "$RESOLVED_TAG" "$ACTUAL_SHA"
fi
chmod +x "$FLEET_BIN"
# Fleet is a multicall binary that dispatches on argv[0]; invoke via a 'fleet' symlink.
FLEET_EXEC="$DL_DIR/fleet"
ln -sf "$(readlink -f "$FLEET_BIN")" "$FLEET_EXEC"
FLEET_BIN="$FLEET_EXEC"

VERIFIED_FROM="anonymous-https:${REPO}@${RESOLVED_TAG}+sidecar"
if [[ -n $API_DIGEST ]]; then
  VERIFIED_FROM="${VERIFIED_FROM}+api-digest"
fi

# ---------------------------------------------------------------------------
# Step 2: Missing/invalid bootstrap secret check (never false-pass!)
# ---------------------------------------------------------------------------
if [[ $BWS_STATE != "present" || $OP_STATE != "present" ]]; then
  json="$(
    REPO="$REPO" TAG="$RESOLVED_TAG" SHA="$ACTUAL_SHA" FROM="$VERIFIED_FROM" \
      BWS_STATE="$BWS_STATE" OP_STATE="$OP_STATE" NOW_ISO="$NOW_ISO" \
      python3 - <<'PY'
import json, os
repo = os.environ["REPO"]
missing = []
remediation = []
if os.environ["BWS_STATE"] != "present":
    missing.append("BWS_ACCESS_TOKEN")
    remediation.append(f"gh secret set BWS_ACCESS_TOKEN -R {repo}  # paste read-only BWS machine-account token on stdin")
if os.environ["OP_STATE"] != "present":
    missing.append("OP_SERVICE_ACCOUNT_TOKEN")
    remediation.append(f"gh secret set OP_SERVICE_ACCOUNT_TOKEN -R {repo}  # paste read-only 1Password service-account token on stdin")
print(json.dumps({
    "schema": "fleet-two-secret-proof/v1",
    "status": "blocked-hands",
    "ok": False,
    "repo": repo,
    "anonymous_download": {
        "ok": True,
        "tag": os.environ["TAG"],
        "sha256": os.environ["SHA"],
        "verified_from": os.environ["FROM"],
    },
    "secrets": {
        "BWS_ACCESS_TOKEN": os.environ["BWS_STATE"],
        "OP_SERVICE_ACCOUNT_TOKEN": os.environ["OP_STATE"],
    },
    "missing_secrets": missing,
    "remediation": remediation,
    "verified_at": os.environ["NOW_ISO"],
}, indent=2, sort_keys=True))
PY
  )"
  emit_result "$json"
  exit 0
fi

# ---------------------------------------------------------------------------
# Step 3: Clean-room verification with ONLY BWS_ACCESS_TOKEN & OP_SERVICE_ACCOUNT_TOKEN
# ---------------------------------------------------------------------------
bws_out_file="$WORK_DIR/bws-list.json"
if ! env -i PATH="$CLEAN_PATH" HOME="$CLEAN_HOME" TMPDIR="$CLEAN_TMP" LC_ALL=C \
  BWS_ACCESS_TOKEN="$BWS_ACCESS_TOKEN" \
  "$BWS_BIN" secret list -o json >"$bws_out_file" 2>/dev/null; then
  rm -f "$bws_out_file"
  fail_proof "bws secret list failed with provided BWS_ACCESS_TOKEN" "$RESOLVED_TAG" "$ACTUAL_SHA"
fi
BWS_SECRET_COUNT="$(
  python3 - "$bws_out_file" <<'PY'
import json, sys
data = json.loads(open(sys.argv[1], encoding="utf-8").read())
if not isinstance(data, list):
    sys.exit(1)
print(len(data))
PY
)" || {
  rm -f "$bws_out_file"
  fail_proof "bws secret list did not return a JSON array" "$RESOLVED_TAG" "$ACTUAL_SHA"
}
rm -f "$bws_out_file"

if ! env -i PATH="$CLEAN_PATH" HOME="$CLEAN_HOME" TMPDIR="$CLEAN_TMP" LC_ALL=C \
  OP_SERVICE_ACCOUNT_TOKEN="$OP_SERVICE_ACCOUNT_TOKEN" \
  "$OP_BIN" whoami >/dev/null 2>&1; then
  fail_proof "op whoami failed with provided OP_SERVICE_ACCOUNT_TOKEN" "$RESOLVED_TAG" "$ACTUAL_SHA"
fi

# Run Fleet App token minting strictly inside env -i with NO GH_TOKEN/GITHUB_TOKEN/REPO_AUTOMATION_TOKEN.
FLEET_GH_ORDER_VAL="app:developing-today"
if ! env -i PATH="$CLEAN_PATH" HOME="$CLEAN_HOME" TMPDIR="$CLEAN_TMP" LC_ALL=C \
  FLEET_GH_ORDER="$FLEET_GH_ORDER_VAL" \
  BWS_ACCESS_TOKEN="$BWS_ACCESS_TOKEN" \
  OP_SERVICE_ACCOUNT_TOKEN="$OP_SERVICE_ACCOUNT_TOKEN" \
  "$FLEET_BIN" gh api "repos/${REPO}/releases?per_page=1" >/dev/null 2>&1; then
  fail_proof "fleet gh api releases?per_page=1 failed under clean-room env -i with FLEET_GH_ORDER=${FLEET_GH_ORDER_VAL}" "$RESOLVED_TAG" "$ACTUAL_SHA"
fi

# Read-only / least-privilege boundary check:
# Fleet App 5612056 MUST NOT have access to repo secrets (expect non-zero / HTTP 403).
SECRETS_BOUNDARY_DENIED="false"
if env -i PATH="$CLEAN_PATH" HOME="$CLEAN_HOME" TMPDIR="$CLEAN_TMP" LC_ALL=C \
  FLEET_GH_ORDER="$FLEET_GH_ORDER_VAL" \
  BWS_ACCESS_TOKEN="$BWS_ACCESS_TOKEN" \
  OP_SERVICE_ACCOUNT_TOKEN="$OP_SERVICE_ACCOUNT_TOKEN" \
  "$FLEET_BIN" gh api "repos/${REPO}/actions/secrets" >/dev/null 2>&1; then
  fail_proof "least-privilege boundary violated: Fleet App token unexpectedly read repos/${REPO}/actions/secrets" "$RESOLVED_TAG" "$ACTUAL_SHA"
else
  SECRETS_BOUNDARY_DENIED="true"
fi

# Also probe `fleet gh api user` (expected denied/403 for an App installation token).
USER_PROBE_DENIED="false"
if ! env -i PATH="$CLEAN_PATH" HOME="$CLEAN_HOME" TMPDIR="$CLEAN_TMP" LC_ALL=C \
  FLEET_GH_ORDER="$FLEET_GH_ORDER_VAL" \
  BWS_ACCESS_TOKEN="$BWS_ACCESS_TOKEN" \
  OP_SERVICE_ACCOUNT_TOKEN="$OP_SERVICE_ACCOUNT_TOKEN" \
  "$FLEET_BIN" gh api user >/dev/null 2>&1; then
  USER_PROBE_DENIED="true"
fi

json="$(
  REPO="$REPO" TAG="$RESOLVED_TAG" SHA="$ACTUAL_SHA" FROM="$VERIFIED_FROM" \
    BWS_STATE="$BWS_STATE" OP_STATE="$OP_STATE" BWS_COUNT="$BWS_SECRET_COUNT" \
    ORDER="$FLEET_GH_ORDER_VAL" SEC_DENIED="$SECRETS_BOUNDARY_DENIED" \
    USER_DENIED="$USER_PROBE_DENIED" NOW_ISO="$NOW_ISO" \
    python3 - <<'PY'
import json, os
print(json.dumps({
    "schema": "fleet-two-secret-proof/v1",
    "status": "pass",
    "ok": True,
    "repo": os.environ["REPO"],
    "anonymous_download": {
        "ok": True,
        "tag": os.environ["TAG"],
        "sha256": os.environ["SHA"],
        "verified_from": os.environ["FROM"],
    },
    "secrets": {
        "BWS_ACCESS_TOKEN": os.environ["BWS_STATE"],
        "OP_SERVICE_ACCOUNT_TOKEN": os.environ["OP_STATE"],
    },
    "bws": {
        "ok": True,
        "secret_count": int(os.environ["BWS_COUNT"]),
    },
    "op": {
        "ok": True,
    },
    "fleet_app": {
        "order": os.environ["ORDER"],
        "ok": True,
        "releases_read_ok": True,
        "secrets_boundary_denied": os.environ["SEC_DENIED"] == "true",
        "user_endpoint_denied": os.environ["USER_DENIED"] == "true",
    },
    "verified_at": os.environ["NOW_ISO"],
}, indent=2, sort_keys=True))
PY
)"
emit_result "$json"
exit 0
