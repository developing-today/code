#!/usr/bin/env bash
# delivery-bootstrap-fleet.sh — Fetch and verify the Fleet binary for fleet-delivery.yml.
#
# Command-line contract (#3352):
#   Declares all options below and parses strictly before any network, subprocess,
#   or file write operation. Unknown flags, stray positionals, duplicate flags,
#   missing/empty option values, or invalid enum values exit 2.
#
# Options:
#   --mode <latest-verified|pinned|current-ref-artifact|build-ref-remotely>
#   --fleet-ref <ref|tag|version>     Required for pinned; optional for others
#   --repo <owner/name>               Default: developing-today/code
#   --asset-name <name>               Default: fleet-x86_64-linux-musl
#   --dest-dir <dir>                  Directory to store verified binary (default: ./fleet-bootstrap)
#   --expected-sha256 <64-hex>        Optional extra SHA-256 pin to enforce
#   --artifact-dir <dir>              Pre-downloaded artifact dir (for current-ref-artifact)
#   --bootstrap-bin <path>            Verified bootstrap Fleet binary (for build-ref-remotely)
#   --bootstrap-sha256 <64-hex>       SHA-256 for --bootstrap-bin (required if --bootstrap-bin set)
#   --remote-build-cmd <cmd>          Command template run with BOOTSTRAP_FLEET_BIN & FLEET_REF (test seam / custom dispatch)
#   --requested-mode <plan-only|promote>  Default: plan-only (controls missing-secret warning level)
#   --out-json <path>                 Write fleet-bootstrap/v1 JSON metadata
#   --github-output <path>            Append key=value outputs
#   --step-summary <path>             Append markdown summary table
#   --gh-bin <path>                   Default: gh
#   --curl-bin <path>                 Default: curl
#   --sha256-bin <path>               Default: sha256sum
#   --now <iso8601>                   Override timestamp (deterministic testing)
#   --dry-run                         Validate and emit planned metadata without downloading/executing
#
# Exit codes:
#   0  verified Fleet binary ready (or dry-run validated)
#   2  usage / argument error
#   3  verification/security refusal (SHA-256 mismatch, missing sidecar, draft release, unverified bootstrap)
#   4  retryable/missing remote resource
set -euo pipefail

usage() {
  cat >&2 <<'EOF'
usage: delivery-bootstrap-fleet.sh --mode <latest-verified|pinned|current-ref-artifact|build-ref-remotely> [OPTIONS]
EOF
}

fail_usage() {
  printf 'delivery-bootstrap-fleet: usage error: %s\n' "$1" >&2
  usage
  exit 2
}

fail_refused() {
  printf 'delivery-bootstrap-fleet: refused: %s\n' "$1" >&2
  exit 3
}

# Defaults (empty string = unset).
MODE=""
FLEET_REF=""
REPO="developing-today/code"
ASSET_NAME="fleet-x86_64-linux-musl"
DEST_DIR="./fleet-bootstrap"
EXPECTED_SHA256=""
ARTIFACT_DIR=""
BOOTSTRAP_BIN=""
BOOTSTRAP_SHA256=""
REMOTE_BUILD_CMD=""
REQUESTED_MODE="plan-only"
OUT_JSON=""
GITHUB_OUTPUT_FILE=""
STEP_SUMMARY_FILE=""
GH_BIN="gh"
CURL_BIN="curl"
SHA256_BIN="sha256sum"
NOW_ISO=""
DRY_RUN=0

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
    if [[ -n ${SEEN_OPT[--dry-run]:-} ]]; then
      fail_usage "duplicate option: --dry-run"
    fi
    SEEN_OPT[--dry-run]=1
    DRY_RUN=1
    shift
    ;;
  --mode)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    MODE="$2"
    shift 2
    ;;
  --fleet-ref)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    FLEET_REF="$2"
    shift 2
    ;;
  --repo)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    REPO="$2"
    shift 2
    ;;
  --asset-name)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    ASSET_NAME="$2"
    shift 2
    ;;
  --dest-dir)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    DEST_DIR="$2"
    shift 2
    ;;
  --expected-sha256)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    EXPECTED_SHA256="$2"
    shift 2
    ;;
  --artifact-dir)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    ARTIFACT_DIR="$2"
    shift 2
    ;;
  --bootstrap-bin)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    BOOTSTRAP_BIN="$2"
    shift 2
    ;;
  --bootstrap-sha256)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    BOOTSTRAP_SHA256="$2"
    shift 2
    ;;
  --remote-build-cmd)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    REMOTE_BUILD_CMD="$2"
    shift 2
    ;;
  --requested-mode)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    REQUESTED_MODE="$2"
    shift 2
    ;;
  --out-json)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    OUT_JSON="$2"
    shift 2
    ;;
  --github-output)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    GITHUB_OUTPUT_FILE="$2"
    shift 2
    ;;
  --step-summary)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    STEP_SUMMARY_FILE="$2"
    shift 2
    ;;
  --gh-bin)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    GH_BIN="$2"
    shift 2
    ;;
  --curl-bin)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    CURL_BIN="$2"
    shift 2
    ;;
  --sha256-bin)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
    SHA256_BIN="$2"
    shift 2
    ;;
  --now)
    require_val "$arg" "${2-}" "$(( $# >= 2 ))"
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
case "$MODE" in
latest-verified | pinned | current-ref-artifact | build-ref-remotely) ;;
"") fail_usage "--mode is required" ;;
*) fail_usage "invalid --mode: $MODE" ;;
esac

case "$REQUESTED_MODE" in
plan-only | promote) ;;
*) fail_usage "invalid --requested-mode: $REQUESTED_MODE" ;;
esac

if ! [[ $REPO =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]]; then
  fail_usage "invalid --repo (expected owner/name): $REPO"
fi

if [[ $MODE == "pinned" && -z $FLEET_REF ]]; then
  fail_usage "--fleet-ref is required when --mode is pinned"
fi

if [[ -n $EXPECTED_SHA256 ]] && ! [[ $EXPECTED_SHA256 =~ ^[0-9a-fA-F]{64}$ ]]; then
  fail_usage "--expected-sha256 must be 64 hex chars"
fi
EXPECTED_SHA256="${EXPECTED_SHA256,,}"

if [[ -n $BOOTSTRAP_BIN && -z $BOOTSTRAP_SHA256 ]]; then
  fail_usage "--bootstrap-sha256 is required when --bootstrap-bin is provided"
fi
if [[ -n $BOOTSTRAP_SHA256 ]] && ! [[ $BOOTSTRAP_SHA256 =~ ^[0-9a-fA-F]{64}$ ]]; then
  fail_usage "--bootstrap-sha256 must be 64 hex chars"
fi
BOOTSTRAP_SHA256="${BOOTSTRAP_SHA256,,}"

# Detect credential readiness WITHOUT printing, logging, or putting secret values on argv.
# Pin LC_ALL=C so [!-~] uses ASCII order instead of UTF-8 locale collation.
is_printable_ascii_secret() {
  local var_name="$1"
  local val="${!var_name:-}"
  [[ -n $val ]] && LC_ALL=C _CHECK_VAL="$val" bash -c '[[ $_CHECK_VAL =~ ^[!-~]+$ ]]'
}
has_bws=0
has_op=0
if is_printable_ascii_secret BWS_ACCESS_TOKEN; then has_bws=1; fi
if is_printable_ascii_secret OP_SERVICE_ACCOUNT_TOKEN; then has_op=1; fi
if [[ $has_bws -eq 1 && $has_op -eq 1 ]]; then
  CREDS_MODE="two-secret"
elif [[ $has_bws -eq 1 ]]; then
  CREDS_MODE="bws-only"
elif [[ $has_op -eq 1 ]]; then
  CREDS_MODE="op-only"
else
  CREDS_MODE="none-plan-only"
fi

if [[ -z $NOW_ISO ]]; then
  NOW_ISO="$(date -u '+%Y-%m-%dT%H:%M:%SZ')"
fi

compute_sha256() {
  local file="$1"
  local raw
  raw="$("$SHA256_BIN" "$file" | awk '{print $1}')"
  if ! [[ $raw =~ ^[0-9a-fA-F]{64}$ ]]; then
    fail_refused "unable to compute sha256 for $file (got '$raw')"
  fi
  printf '%s' "${raw,,}"
}

extract_sidecar_sha256() {
  local sidecar="$1"
  local raw
  raw="$(awk '{print $1; exit}' "$sidecar")"
  if ! [[ $raw =~ ^[0-9a-fA-F]{64}$ ]]; then
    fail_refused "invalid sha256 sidecar contents in $sidecar"
  fi
  printf '%s' "${raw,,}"
}

verify_digest() {
  local file="$1"
  local want="$2"
  local label="$3"
  local got
  got="$(compute_sha256 "$file")"
  if [[ $got != "$want" ]]; then
    fail_refused "sha256 mismatch against $label: expected $want, got $got"
  fi
}

write_metadata() {
  local version="$1"
  local tag="$2"
  local sha256="$3"
  local bin_path="$4"
  local verified_from="$5"

  local json
  json="$(
    MODE="$MODE" VERSION="$version" TAG="$tag" REF="$FLEET_REF" \
      SHA256="$sha256" BIN_PATH="$bin_path" VERIFIED_FROM="$verified_from" \
      VERIFIED_AT="$NOW_ISO" CREDS_MODE="$CREDS_MODE" \
      python3 - <<'PY'
import json, os
doc = {
    "schema": "fleet-bootstrap/v1",
    "mode": os.environ["MODE"],
    "version": os.environ["VERSION"],
    "tag": os.environ["TAG"],
    "ref": os.environ["REF"],
    "sha256": os.environ["SHA256"],
    "binary_path": os.environ["BIN_PATH"],
    "verified_from": os.environ["VERIFIED_FROM"],
    "verified_at": os.environ["VERIFIED_AT"],
    "credentials_mode": os.environ["CREDS_MODE"],
}
print(json.dumps(doc, indent=2, sort_keys=True))
PY
  )"

  if [[ -n $OUT_JSON ]]; then
    mkdir -p "$(dirname "$OUT_JSON")"
    printf '%s\n' "$json" >"$OUT_JSON"
  fi

  if [[ -n $GITHUB_OUTPUT_FILE ]]; then
    mkdir -p "$(dirname "$GITHUB_OUTPUT_FILE")"
    {
      printf 'fleet_bin=%s\n' "$bin_path"
      printf 'fleet_version=%s\n' "$version"
      printf 'fleet_tag=%s\n' "$tag"
      printf 'fleet_sha256=%s\n' "$sha256"
      printf 'fleet_mode=%s\n' "$MODE"
      printf 'credentials_mode=%s\n' "$CREDS_MODE"
    } >>"$GITHUB_OUTPUT_FILE"
  fi

  if [[ -n $STEP_SUMMARY_FILE ]]; then
    mkdir -p "$(dirname "$STEP_SUMMARY_FILE")"
    {
      printf '### Fleet bootstrap\n\n'
      printf '| Field | Value |\n| --- | --- |\n'
      printf '| Mode | `%s` |\n' "$MODE"
      printf '| Tag / Version | `%s` / `%s` |\n' "$tag" "$version"
      printf '| SHA-256 | `%s` |\n' "$sha256"
      printf '| Verified from | `%s` |\n' "$verified_from"
      printf '| Credentials mode | `%s` |\n' "$CREDS_MODE"
      if [[ $CREDS_MODE == "none-plan-only" && $REQUESTED_MODE == "promote" ]]; then
        printf '\n> Note: neither `BWS_ACCESS_TOKEN` nor `OP_SERVICE_ACCOUNT_TOKEN` is set; Fleet App token minting and deployment secret retrieval will not be available for live promotion.\n'
      fi
      printf '\n'
    } >>"$STEP_SUMMARY_FILE"
  fi

  printf '%s\n' "$json"
}

if [[ $DRY_RUN -eq 1 ]]; then
  write_metadata "${FLEET_REF:-latest-verified}" "${FLEET_REF:-dry-run}" "${EXPECTED_SHA256:-}" "$DEST_DIR/$ASSET_NAME" "dry-run"
  exit 0
fi

mkdir -p "$DEST_DIR"
BIN_PATH="$DEST_DIR/$ASSET_NAME"
SIDECAR_PATH="$DEST_DIR/${ASSET_NAME}.sha256"
SIDECAR_NAME="${ASSET_NAME}.sha256"

# Helper: download and verify a specific GitHub Release tag (never draft).
fetch_release_tag() {
  local tag="$1"
  local tag_enc rel_file
  tag_enc="$(python3 -c 'import sys, urllib.parse; print(urllib.parse.quote(sys.argv[1], safe="/"))' "$tag")"
  rel_file="$(mktemp)"
  "$GH_BIN" api "repos/${REPO}/releases/tags/${tag_enc}" >"$rel_file" || {
    rm -f "$rel_file"
    printf 'delivery-bootstrap-fleet: release not found: %s\n' "$tag" >&2
    exit 4
  }

  local parsed
  parsed="$(
    ASSET_NAME="$ASSET_NAME" SIDECAR_NAME="$SIDECAR_NAME" REL_FILE="$rel_file" \
      python3 - <<'PY'
import json, os, sys
with open(os.environ["REL_FILE"], "r", encoding="utf-8") as fh:
    data = json.load(fh)
if data.get("draft"):
    print("DRAFT", file=sys.stderr)
    sys.exit(3)
assets = {a.get("name"): a for a in data.get("assets", []) if isinstance(a, dict)}
bin_asset = assets.get(os.environ["ASSET_NAME"])
side_asset = assets.get(os.environ["SIDECAR_NAME"])
if not bin_asset or not side_asset:
    print("MISSING_ASSETS", file=sys.stderr)
    sys.exit(3)
digest = bin_asset.get("digest") or ""
if digest.startswith("sha256:"):
    digest = digest[len("sha256:"):].lower()
print(bin_asset.get("browser_download_url", ""))
print(side_asset.get("browser_download_url", ""))
print(digest)
print(data.get("target_commitish", ""))
PY
  )" || fail_refused "release $tag is a draft or missing $ASSET_NAME / $SIDECAR_NAME"

  local bin_url side_url api_digest target_sha
  bin_url="$(printf '%s\n' "$parsed" | sed -n '1p')"
  side_url="$(printf '%s\n' "$parsed" | sed -n '2p')"
  api_digest="$(printf '%s\n' "$parsed" | sed -n '3p')"
  target_sha="$(printf '%s\n' "$parsed" | sed -n '4p')"

  [[ -n $bin_url && -n $side_url ]] || fail_refused "release $tag missing asset download URLs"

  "$CURL_BIN" -fsSL -o "$BIN_PATH" "$bin_url" || fail_refused "failed to download $bin_url"
  "$CURL_BIN" -fsSL -o "$SIDECAR_PATH" "$side_url" || fail_refused "failed to download $side_url"

  local sidecar_sha actual_sha
  sidecar_sha="$(extract_sidecar_sha256 "$SIDECAR_PATH")"
  actual_sha="$(compute_sha256 "$BIN_PATH")"

  if [[ $actual_sha != "$sidecar_sha" ]]; then
    fail_refused "sha256 mismatch for $tag: sidecar=$sidecar_sha actual=$actual_sha"
  fi
  if [[ -n $api_digest && $actual_sha != "$api_digest" ]]; then
    fail_refused "sha256 mismatch for $tag: github-api-digest=$api_digest actual=$actual_sha"
  fi
  if [[ -n $EXPECTED_SHA256 && $actual_sha != "$EXPECTED_SHA256" ]]; then
    fail_refused "sha256 mismatch for $tag: expected-pin=$EXPECTED_SHA256 actual=$actual_sha"
  fi

  chmod +x "$BIN_PATH"
  RESOLVED_TAG="$tag"
  RESOLVED_VERSION="$tag"
  if [[ -n $target_sha ]]; then
    RESOLVED_VERSION="${tag} (${target_sha:0:12})"
  fi
  RESOLVED_SHA256="$actual_sha"
  VERIFIED_FROM="github-release:${REPO}@${tag}"
  if [[ -n $api_digest ]]; then
    VERIFIED_FROM="${VERIFIED_FROM}+api-digest+sidecar"
  else
    VERIFIED_FROM="${VERIFIED_FROM}+sidecar"
  fi
}

resolve_latest_verified_tag() {
  local releases_file
  releases_file="$(mktemp)"
  "$GH_BIN" api "repos/${REPO}/releases?per_page=100" >"$releases_file" || {
    rm -f "$releases_file"
    printf 'delivery-bootstrap-fleet: failed to list releases for %s\n' "$REPO" >&2
    exit 4
  }
  local tag
  tag="$(
    ASSET_NAME="$ASSET_NAME" SIDECAR_NAME="$SIDECAR_NAME" RELEASES_FILE="$releases_file" \
      python3 - <<'PY'
import json, os, sys
with open(os.environ["RELEASES_FILE"], "r", encoding="utf-8") as fh:
    items = json.load(fh)
asset_name = os.environ["ASSET_NAME"]
sidecar_name = os.environ["SIDECAR_NAME"]

# Prefer verified SemVer fleet/v* releases first, then fleet-static-* releases.
semver_candidates = []
static_candidates = []
for rel in items:
    if not isinstance(rel, dict) or rel.get("draft"):
        continue
    tag = str(rel.get("tag_name", ""))
    names = {a.get("name") for a in rel.get("assets", []) if isinstance(a, dict) and a.get("state", "uploaded") == "uploaded"}
    if asset_name not in names or sidecar_name not in names:
        continue
    pub = str(rel.get("published_at") or rel.get("created_at") or "")
    if tag.startswith("fleet/v"):
        semver_candidates.append((pub, tag))
    elif tag.startswith("fleet-static-"):
        static_candidates.append((pub, tag))

if semver_candidates:
    semver_candidates.sort(reverse=True)
    print(semver_candidates[0][1])
elif static_candidates:
    static_candidates.sort(reverse=True)
    print(static_candidates[0][1])
else:
    sys.exit(4)
PY
  )" || {
    printf 'delivery-bootstrap-fleet: no verified Fleet release with %s and %s found in %s\n' "$ASSET_NAME" "$SIDECAR_NAME" "$REPO" >&2
    exit 4
  }
  printf '%s' "$tag"
}

case "$MODE" in
latest-verified)
  tag="$(resolve_latest_verified_tag)"
  fetch_release_tag "$tag"
  ;;

pinned)
  fetch_release_tag "$FLEET_REF"
  ;;

current-ref-artifact)
  if [[ -z $ARTIFACT_DIR ]]; then
    fail_usage "--artifact-dir is required for --mode current-ref-artifact"
  fi
  if [[ ! -f "$ARTIFACT_DIR/$ASSET_NAME" ]]; then
    fail_refused "current-ref artifact missing: $ARTIFACT_DIR/$ASSET_NAME (refusing to fall back to unverified binary)"
  fi
  if [[ ! -f "$ARTIFACT_DIR/$SIDECAR_NAME" ]]; then
    fail_refused "current-ref artifact missing sha256 sidecar: $ARTIFACT_DIR/$SIDECAR_NAME"
  fi
  cp "$ARTIFACT_DIR/$ASSET_NAME" "$BIN_PATH"
  cp "$ARTIFACT_DIR/$SIDECAR_NAME" "$SIDECAR_PATH"
  sidecar_sha="$(extract_sidecar_sha256 "$SIDECAR_PATH")"
  verify_digest "$BIN_PATH" "$sidecar_sha" "artifact-sidecar"
  if [[ -n $EXPECTED_SHA256 ]]; then
    verify_digest "$BIN_PATH" "$EXPECTED_SHA256" "expected-pin"
  fi
  chmod +x "$BIN_PATH"
  RESOLVED_TAG="${FLEET_REF:-current-ref-artifact}"
  RESOLVED_VERSION="artifact:${RESOLVED_TAG}"
  RESOLVED_SHA256="$sidecar_sha"
  VERIFIED_FROM="workflow-artifact:${ARTIFACT_DIR}"
  ;;

build-ref-remotely)
  if [[ -z $FLEET_REF ]]; then
    fail_usage "--fleet-ref is required for --mode build-ref-remotely"
  fi
  # Step 1: Ensure we have an ALREADY VERIFIED bootstrap Fleet binary (never an unpublished copy of itself).
  if [[ -n $BOOTSTRAP_BIN ]]; then
    [[ -f $BOOTSTRAP_BIN ]] || fail_refused "bootstrap binary not found: $BOOTSTRAP_BIN"
    verify_digest "$BOOTSTRAP_BIN" "$BOOTSTRAP_SHA256" "bootstrap-sha256"
    BOOT_BIN="$BOOTSTRAP_BIN"
    BOOT_SHA="$BOOTSTRAP_SHA256"
    BOOT_TAG="provided-bootstrap"
  else
    boot_tag="$(resolve_latest_verified_tag)"
    fetch_release_tag "$boot_tag"
    BOOT_BIN="$DEST_DIR/bootstrap-${ASSET_NAME}"
    cp "$BIN_PATH" "$BOOT_BIN"
    chmod +x "$BOOT_BIN"
    BOOT_SHA="$RESOLVED_SHA256"
    BOOT_TAG="$RESOLVED_TAG"
  fi
  # Step 2: Dispatch remote build using the verified bootstrap Fleet binary.
  if [[ -n $REMOTE_BUILD_CMD ]]; then
    OUT_BIN_PATH="$BIN_PATH" OUT_SIDECAR_PATH="$SIDECAR_PATH" \
      BOOTSTRAP_FLEET_BIN="$BOOT_BIN" BOOTSTRAP_FLEET_SHA256="$BOOT_SHA" \
      FLEET_REF="$FLEET_REF" bash -c "$REMOTE_BUILD_CMD" || {
      printf 'delivery-bootstrap-fleet: remote build command failed for ref %s\n' "$FLEET_REF" >&2
      exit 4
    }
  else
    "$BOOT_BIN" queue dispatch --workflow fleet-static-release.yml --ref "$FLEET_REF" || {
      printf 'delivery-bootstrap-fleet: failed to dispatch remote Fleet build via bootstrap binary %s\n' "$BOOT_TAG" >&2
      exit 4
    }
    fail_refused "remote build dispatched via verified bootstrap $BOOT_TAG; re-run with --mode pinned or --mode current-ref-artifact once the build artifact publishes"
  fi
  [[ -f $BIN_PATH && -f $SIDECAR_PATH ]] || fail_refused "remote build did not produce $BIN_PATH and $SIDECAR_PATH"
  sidecar_sha="$(extract_sidecar_sha256 "$SIDECAR_PATH")"
  verify_digest "$BIN_PATH" "$sidecar_sha" "remote-build-sidecar"
  if [[ -n $EXPECTED_SHA256 ]]; then
    verify_digest "$BIN_PATH" "$EXPECTED_SHA256" "expected-pin"
  fi
  chmod +x "$BIN_PATH"
  RESOLVED_TAG="built:${FLEET_REF}"
  RESOLVED_VERSION="remote-build:${FLEET_REF} (boot:${BOOT_TAG})"
  RESOLVED_SHA256="$sidecar_sha"
  VERIFIED_FROM="remote-build-via-verified-bootstrap:${BOOT_TAG}@${BOOT_SHA:0:12}"
  ;;
esac

if [[ $CREDS_MODE == "none-plan-only" && $REQUESTED_MODE == "promote" ]]; then
  printf 'delivery-bootstrap-fleet: warning: neither BWS_ACCESS_TOKEN nor OP_SERVICE_ACCOUNT_TOKEN is set; plan-only works, promote jobs requiring Fleet secrets/App token will need them.\n' >&2
fi

write_metadata "$RESOLVED_VERSION" "$RESOLVED_TAG" "$RESOLVED_SHA256" "$BIN_PATH" "$VERIFIED_FROM"
