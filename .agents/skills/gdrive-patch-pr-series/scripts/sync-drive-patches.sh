#!/usr/bin/env bash
# Regenerate numbered git format-patch files for a local branch and sync them
# (along with optional PR_SERIES_MANIFEST.{md,json} and README.md) into the
# maintained Google Drive `antigravity-patches` folder, pruning stale remote
# `.patch` files safely via `gdrive mutate trash` and updating `drive-ids.json`.
#
# Usage:
#   sync-drive-patches.sh [OPTIONS] <repo_path> <drive_repo_folder_name> <branch_name> [base_ref]
set -euo pipefail
shopt -s inherit_errexit

usage() {
  cat <<'EOF'
Usage:
  sync-drive-patches.sh [OPTIONS] <repo_path> <drive_repo_folder_name> <branch_name> [base_ref]

Positional arguments:
  repo_path               Path to local git repository
  drive_repo_folder_name  Target repo folder name in Drive (e.g. developing-today-code)
  branch_name             Git branch/ref to export (e.g. feat/id-multiplatform-suite)
  base_ref                Base git ref (default: main)

Options:
  -n, --dry-run           Inspect git & Drive read-only and print planned actions;
                          performs ZERO gdrive mutate calls and ZERO writes to
                          local OUT_DIR or drive-ids.json.
  --manifest-dir <dir>    Explicit directory to search for PR_SERIES_MANIFEST.md
                          and PR_SERIES_MANIFEST.json (overrides MANIFEST_DIR env).
  --repo-key <owner/repo> Explicit top-level repo key for drive-ids.json.
  --base <ref>            Explicit base ref (alternative to 4th positional arg).
  --no-prune              Skip trashing stale remote *.patch files.
  --cleanup-legacy        After live sync succeeds, remove superseded local `__`
                          branch staging dir (and empty parent `__` repo dir).
  -h, --help              Show this help and exit 0.

Environment variable overrides:
  GDRIVE_BIN              gdrive binary path (default: gdrive)
  PATCHES_ROOT            Local staging root (default: /home/antigravity/.local/patches)
  DRIVE_IDS_FILE          Path to drive-ids.json (default: ${PATCHES_ROOT}/drive-ids.json)
  DRIVE_ROOT_ID           Root Drive folder ID (default: drive-ids.json .root or 1ZNKbOdDAIMMA8cX3-NmCjXIwvJKca3Za)
  MANIFEST_DIR            Optional default manifest directory (overridden by --manifest-dir)
  SYNC_NOW_UTC            Optional fixed ISO-8601 UTC timestamp for deterministic runs
EOF
}

die() {
  echo "ERROR: $*" >&2
  exit 1
}

DRY_RUN=0
NO_PRUNE=0
CLEANUP_LEGACY=0
MANIFEST_DIR_OPT="${MANIFEST_DIR:-}"
REPO_KEY_OPT=""
REPO_KEY_EXPLICIT=0
BASE_REF_OPT=""
POSITIONAL=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    -n|--dry-run)
      DRY_RUN=1
      shift
      ;;
    --no-prune)
      NO_PRUNE=1
      shift
      ;;
    --cleanup-legacy)
      CLEANUP_LEGACY=1
      shift
      ;;
    --manifest-dir)
      [[ $# -ge 2 ]] || die "--manifest-dir requires a directory argument"
      MANIFEST_DIR_OPT="$2"
      shift 2
      ;;
    --manifest-dir=*)
      MANIFEST_DIR_OPT="${1#*=}"
      shift
      ;;
    --repo-key)
      [[ $# -ge 2 ]] || die "--repo-key requires an argument"
      REPO_KEY_OPT="$2"
      REPO_KEY_EXPLICIT=1
      shift 2
      ;;
    --repo-key=*)
      REPO_KEY_OPT="${1#*=}"
      REPO_KEY_EXPLICIT=1
      shift
      ;;
    --base)
      [[ $# -ge 2 ]] || die "--base requires a git ref argument"
      BASE_REF_OPT="$2"
      shift 2
      ;;
    --base=*)
      BASE_REF_OPT="${1#*=}"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    --)
      shift
      while [[ $# -gt 0 ]]; do
        POSITIONAL+=("$1")
        shift
      done
      ;;
    -*)
      echo "ERROR: Unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
    *)
      POSITIONAL+=("$1")
      shift
      ;;
  esac
done

if [[ ${#POSITIONAL[@]} -lt 3 || ${#POSITIONAL[@]} -gt 4 ]]; then
  usage >&2
  exit 2
fi

REPO_PATH="${POSITIONAL[0]}"
DRIVE_REPO_NAME="${POSITIONAL[1]}"
BRANCH="${POSITIONAL[2]}"
if [[ -n "$BASE_REF_OPT" ]]; then
  BASE_REF="$BASE_REF_OPT"
elif [[ ${#POSITIONAL[@]} -ge 4 ]]; then
  BASE_REF="${POSITIONAL[3]}"
else
  BASE_REF="main"
fi

GDRIVE_BIN="${GDRIVE_BIN:-gdrive}"
PATCHES_ROOT="${PATCHES_ROOT:-/home/antigravity/.local/patches}"
DRIVE_IDS_FILE="${DRIVE_IDS_FILE:-${PATCHES_ROOT}/drive-ids.json}"
DEFAULT_ROOT_ID="1ZNKbOdDAIMMA8cX3-NmCjXIwvJKca3Za"

command -v python3 >/dev/null 2>&1 || die "python3 is required"
PYTHON_BIN="$(python3 -c 'import sys; print(sys.executable)')" || die "failed to resolve python3 executable"
command -v git >/dev/null 2>&1 || die "git is required"
if [[ "$GDRIVE_BIN" == */* ]]; then
  [[ -x "$GDRIVE_BIN" ]] || die "GDRIVE_BIN is not executable: $GDRIVE_BIN"
else
  command -v "$GDRIVE_BIN" >/dev/null 2>&1 || die "gdrive CLI not found in PATH (GDRIVE_BIN=$GDRIVE_BIN)"
fi

DRIVE_REPO_SAFE="${DRIVE_REPO_NAME//\//-}"
BRANCH_SAFE="${BRANCH//\//-}"

validate_safe_segment() {
  local label="$1"
  local val="$2"
  [[ -n "$val" ]] || die "${label} cannot be empty"
  [[ "$val" != [[:space:]]* && "$val" != *[[:space:]] ]] || die "${label} cannot have leading or trailing whitespace"
  [[ "$val" != "." && "$val" != ".." ]] || die "${label} cannot be '.' or '..'"
  [[ "$val" != */* ]] || die "${label} cannot contain '/'"
  [[ "$val" != -* ]] || die "${label} cannot start with '-'"
  if [[ "$val" =~ [[:cntrl:]] ]]; then
    die "${label} cannot contain control characters"
  fi
}

validate_repo_key() {
  local val="$1"
  [[ -n "$val" ]] || die "repo_key cannot be empty"
  [[ "$val" != [[:space:]]* && "$val" != *[[:space:]] ]] || die "repo_key cannot have leading or trailing whitespace"
  [[ "$val" != "root" ]] || die "repo_key cannot be reserved top-level key 'root'"
  [[ "$val" != "." && "$val" != ".." ]] || die "repo_key cannot be '.' or '..'"
  [[ "$val" != /* && "$val" != */ ]] || die "repo_key cannot start or end with '/'"
  [[ "$val" != -* ]] || die "repo_key cannot start with '-'"
  [[ "$val" != *//* ]] || die "repo_key cannot contain empty path segments ('//')"
  if [[ "$val" =~ [[:cntrl:]] ]]; then
    die "repo_key cannot contain control characters"
  fi
  local seg
  local IFS='/'
  local -a parts
  read -r -a parts <<< "$val"
  for seg in "${parts[@]}"; do
    [[ -n "$seg" && "$seg" != "." && "$seg" != ".." ]] || die "repo_key contains unsafe segment: '${val}'"
    [[ "$seg" != -* ]] || die "repo_key segment cannot start with '-': '${val}'"
  done
  local flattened="${val//\//__}"
  [[ -n "$flattened" && "$flattened" != "." && "$flattened" != ".." && "$flattened" != */* && "$flattened" != -* ]] \
    || die "repo_key resolves to unsafe directory name: '${val}'"
}

verify_strict_containment() {
  local label="$1"
  local root_dir="$2"
  local target_dir="$3"
  "$PYTHON_BIN" - "$label" "$root_dir" "$target_dir" <<'PY'
import pathlib, sys
label, root_s, target_s = sys.argv[1:4]
root = pathlib.Path(root_s).resolve()
target = pathlib.Path(target_s).resolve()
if target == root or not target.is_relative_to(root):
    sys.stderr.write(f"ERROR: {label} ({target}) is not strictly inside PATCHES_ROOT ({root})\n")
    sys.exit(1)
PY
}

is_safe_distinct_legacy_branch() {
  local out_dir="$1"
  local legacy_repo_dir="$2"
  local legacy_branch_dir="$3"
  [[ -d "$legacy_branch_dir" ]] || return 1
  [[ ! -L "$legacy_repo_dir" && ! -L "$legacy_branch_dir" ]] || return 1
  [[ "$legacy_branch_dir" != "$out_dir" ]] || return 1
  [[ ! "$legacy_branch_dir" -ef "$out_dir" ]] || return 1
  "$PYTHON_BIN" - "$out_dir" "$legacy_branch_dir" <<'PY'
import pathlib, sys
out_res = pathlib.Path(sys.argv[1]).resolve()
leg_res = pathlib.Path(sys.argv[2]).resolve()
if leg_res == out_res or out_res.is_relative_to(leg_res) or leg_res.is_relative_to(out_res):
    sys.exit(1)
PY
}

validate_safe_segment "drive_repo_folder_name" "$DRIVE_REPO_SAFE"
validate_safe_segment "branch_name" "$BRANCH_SAFE"
if [[ "$REPO_KEY_EXPLICIT" -eq 1 ]]; then
  validate_repo_key "$REPO_KEY_OPT"
fi

if [[ -n "$MANIFEST_DIR_OPT" && ! -d "$MANIFEST_DIR_OPT" ]]; then
  die "manifest directory does not exist: $MANIFEST_DIR_OPT"
fi

if [[ ! -d "$REPO_PATH" ]]; then
  die "repository path does not exist: $REPO_PATH"
fi

git -C "$REPO_PATH" rev-parse --git-dir >/dev/null 2>&1 || die "not a git repository: $REPO_PATH"
BASE_SHA="$(git -C "$REPO_PATH" rev-parse --verify "${BASE_REF}^{commit}" 2>/dev/null)" || die "invalid base ref: $BASE_REF"
HEAD_SHA="$(git -C "$REPO_PATH" rev-parse --verify "${BRANCH}^{commit}" 2>/dev/null)" || die "invalid branch/ref: $BRANCH"

# Determine whether target $BRANCH is actually checked out in $REPO_PATH (never bleed into tags/remote-refs/SHAs/detached-HEAD)
IS_BARE_REPO="$(git -C "$REPO_PATH" rev-parse --is-bare-repository 2>/dev/null || echo "false")"
CURRENT_HEAD_SHA="$(git -C "$REPO_PATH" rev-parse --verify HEAD 2>/dev/null || true)"
CURRENT_BRANCH_NAME="$(git -C "$REPO_PATH" symbolic-ref --quiet --short HEAD 2>/dev/null || true)"
BRANCH_IS_CHECKED_OUT=0
if [[ "$IS_BARE_REPO" != "true" && -n "$CURRENT_HEAD_SHA" && "$CURRENT_HEAD_SHA" == "$HEAD_SHA" ]]; then
  if [[ "$BRANCH" == "HEAD" ]] \
     || [[ -n "$CURRENT_BRANCH_NAME" && ( "$BRANCH" == "$CURRENT_BRANCH_NAME" || "$BRANCH" == "refs/heads/${CURRENT_BRANCH_NAME}" ) ]]; then
    BRANCH_IS_CHECKED_OUT=1
  fi
fi

# Validate existing drive-ids.json up front, reject unmapped reserved 'root' folder key before any Drive calls, and derive DRIVE_ROOT_ID
RESOLVED_ROOT_ID="$("$PYTHON_BIN" - "$DRIVE_IDS_FILE" "${DRIVE_ROOT_ID:-}" "$DEFAULT_ROOT_ID" "$REPO_KEY_EXPLICIT" "$DRIVE_REPO_SAFE" <<'PY'
import json, pathlib, sys
ids_path = pathlib.Path(sys.argv[1])
env_root = sys.argv[2].strip()
default_root = sys.argv[3].strip()
repo_key_explicit = int(sys.argv[4])
drive_repo_safe = sys.argv[5]
existing_root = ""
data = {}
if ids_path.exists():
    try:
        loaded = json.loads(ids_path.read_text(encoding="utf-8"))
    except Exception as exc:
        sys.stderr.write(f"ERROR: invalid JSON in {ids_path}: {exc}\n")
        sys.exit(1)
    if not isinstance(loaded, dict):
        sys.stderr.write(f"ERROR: {ids_path} must contain a JSON object\n")
        sys.exit(1)
    data = loaded
    if "root" in data and data["root"] is not None and not isinstance(data["root"], str):
        sys.stderr.write(f"ERROR: {ids_path} top-level key 'root' must be a string folder ID\n")
        sys.exit(1)
    if isinstance(data.get("root"), str) and data["root"].strip():
        existing_root = data["root"].strip()
if not repo_key_explicit and drive_repo_safe == "root":
    has_non_root_mapping = any(
        k != "root" and isinstance(v, dict) and v.get("drive_folder_name") == "root"
        for k, v in data.items()
    )
    if not has_non_root_mapping:
        sys.stderr.write(
            "ERROR: drive_repo_folder_name 'root' resolves to reserved drive-ids.json key 'root' "
            "(pass --repo-key <owner/repo> explicitly)\n"
        )
        sys.exit(1)
print(env_root or existing_root or default_root)
PY
)" || exit 1
DRIVE_ROOT_ID="$RESOLVED_ROOT_ID"

OUT_REPO_DIR="${PATCHES_ROOT}/${DRIVE_REPO_SAFE}"
OUT_DIR="${OUT_REPO_DIR}/${BRANCH_SAFE}"

# Verify OUT_REPO_DIR & OUT_DIR are strictly nested under PATCHES_ROOT and are not symlinks
verify_strict_containment "OUT_REPO_DIR" "$PATCHES_ROOT" "$OUT_REPO_DIR"
verify_strict_containment "OUT_DIR" "$PATCHES_ROOT" "$OUT_DIR"
[[ ! -L "$OUT_REPO_DIR" ]] || die "OUT_REPO_DIR cannot be a symlink: $OUT_REPO_DIR"
[[ ! -L "$OUT_DIR" ]] || die "OUT_DIR cannot be a symlink: $OUT_DIR"
if [[ "$REPO_KEY_EXPLICIT" -eq 1 ]]; then
  verify_strict_containment "LEGACY_REPO_DIR" "$PATCHES_ROOT" "${PATCHES_ROOT}/${REPO_KEY_OPT//\//__}"
  verify_strict_containment "LEGACY_BRANCH_DIR" "$PATCHES_ROOT" "${PATCHES_ROOT}/${REPO_KEY_OPT//\//__}/${BRANCH//\//__}"
fi

# Separate STAGE_DIR (copied verbatim to OUT_DIR) and META_DIR (transient JSON/plan files)
STAGE_DIR="$(mktemp -d "${TMPDIR:-/tmp}/sync-drive-patches.stage.XXXXXX")"
META_DIR="$(mktemp -d "${TMPDIR:-/tmp}/sync-drive-patches.meta.XXXXXX")"
trap 'rm -rf -- "$STAGE_DIR" "$META_DIR"' EXIT

# Generate numbered binary patches into hermetic staging directory
git -C "$REPO_PATH" format-patch \
  --binary \
  --no-cover-letter \
  --suffix=.patch \
  --output-directory "$STAGE_DIR" \
  "${BASE_SHA}..${HEAD_SHA}" >/dev/null

# Enumerate staged *.patch files via file-based JSON metadata (avoids argv/ARG_MAX limits)
PATCH_COUNT="$("$PYTHON_BIN" - "$STAGE_DIR" "$META_DIR/patches.json" <<'PY'
import json, pathlib, sys
stage_dir = pathlib.Path(sys.argv[1])
out_path = pathlib.Path(sys.argv[2])
patches = sorted(
    (p.name for p in stage_dir.iterdir() if p.is_file() and p.name.endswith(".patch")),
    key=lambda name: name.encode("utf-8"),
)
out_path.write_text(json.dumps(patches), encoding="utf-8")
print(len(patches))
PY
)" || exit 1

if [[ "$PATCH_COUNT" -eq 0 ]]; then
  echo "INFO: 0 commits in ${BASE_REF}..${BRANCH}; will sync README/manifests and prune any stale remote *.patch files."
fi

# Discover, validate, and stage PR_SERIES_MANIFEST.{md,json} (branch-aware!)
STAGED_MANIFESTS=()
MANIFEST_SOURCES=()
for manifest_name in "PR_SERIES_MANIFEST.md" "PR_SERIES_MANIFEST.json"; do
  src_label=""
  if [[ -n "$MANIFEST_DIR_OPT" && -f "${MANIFEST_DIR_OPT}/${manifest_name}" ]]; then
    cp -- "${MANIFEST_DIR_OPT}/${manifest_name}" "${STAGE_DIR}/${manifest_name}"
    src_label="manifest-dir:${MANIFEST_DIR_OPT}/${manifest_name}"
  elif [[ "$BRANCH_IS_CHECKED_OUT" -eq 1 && -f "${REPO_PATH}/${manifest_name}" ]]; then
    cp -- "${REPO_PATH}/${manifest_name}" "${STAGE_DIR}/${manifest_name}"
    src_label="repo-root:${REPO_PATH}/${manifest_name}"
  elif [[ "$(git -C "$REPO_PATH" cat-file -t "${HEAD_SHA}:${manifest_name}" 2>/dev/null || true)" == "blob" ]]; then
    git -C "$REPO_PATH" cat-file blob "${HEAD_SHA}:${manifest_name}" > "${STAGE_DIR}/${manifest_name}"
    src_label="branch-tree:${BRANCH}:${manifest_name}"
  elif [[ -f "${OUT_DIR}/${manifest_name}" ]]; then
    cp -- "${OUT_DIR}/${manifest_name}" "${STAGE_DIR}/${manifest_name}"
    src_label="existing-out-dir:${OUT_DIR}/${manifest_name}"
  fi
  if [[ -n "$src_label" ]]; then
    STAGED_MANIFESTS+=("$manifest_name")
    MANIFEST_SOURCES+=("${manifest_name}=${src_label}")
  fi
done

if [[ -f "${STAGE_DIR}/PR_SERIES_MANIFEST.json" ]]; then
  "$PYTHON_BIN" -c 'import json, sys; json.load(open(sys.argv[1], encoding="utf-8"))' "${STAGE_DIR}/PR_SERIES_MANIFEST.json" \
    || die "PR_SERIES_MANIFEST.json is not valid JSON"
fi

# Persist manifest metadata inside META_DIR (at most 2 items)
"$PYTHON_BIN" - "$META_DIR/manifests.json" "$META_DIR/manifest_sources.json" \
  "${#STAGED_MANIFESTS[@]}" "${STAGED_MANIFESTS[@]}" "${MANIFEST_SOURCES[@]}" <<'PY'
import json, pathlib, sys
m_path = pathlib.Path(sys.argv[1])
s_path = pathlib.Path(sys.argv[2])
m_count = int(sys.argv[3])
manifests = sys.argv[4:4 + m_count]
sources = sys.argv[4 + m_count:]
m_path.write_text(json.dumps(manifests), encoding="utf-8")
s_path.write_text(json.dumps(sources), encoding="utf-8")
PY

# ============================================================================
# Drive Helper Functions (file-backed JSON, strict readonly ls --max 0 --json)
# ============================================================================

gdrive_ls_json_to_file() {
  local folder_id="$1"
  local out_file="$2"
  local raw_file="${out_file}.raw"
  "$GDRIVE_BIN" readonly ls "$folder_id" --max 0 --json > "$raw_file" || return 1
  "$PYTHON_BIN" - "$raw_file" "$out_file" <<'PY' || return 1
import json, pathlib, sys
raw_path = pathlib.Path(sys.argv[1])
out_path = pathlib.Path(sys.argv[2])
try:
    parsed = json.loads(raw_path.read_text(encoding="utf-8"))
except Exception as exc:
    sys.stderr.write(f"ERROR: gdrive readonly ls returned invalid JSON: {exc}\n")
    sys.exit(1)
if not isinstance(parsed, list):
    sys.stderr.write("ERROR: gdrive readonly ls did not return a JSON list\n")
    sys.exit(1)
out_path.write_text(json.dumps(parsed), encoding="utf-8")
PY
  rm -f -- "$raw_file"
}

find_folder_in_ls_file() {
  local ls_file="$1"
  local target_name="$2"
  "$PYTHON_BIN" - "$ls_file" "$target_name" <<'PY' || return 1
import json, pathlib, sys
items = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
if not isinstance(items, list):
    sys.stderr.write("ERROR: expected JSON list from gdrive folder listing\n")
    sys.exit(1)
name = sys.argv[2]
matches = [
    it for it in items
    if isinstance(it, dict)
    and it.get("mimeType") == "application/vnd.google-apps.folder"
    and it.get("name") == name
    and isinstance(it.get("id"), str)
    and it["id"]
]
matches.sort(key=lambda it: it.get("modifiedTime", ""), reverse=True)
if matches:
    print(matches[0]["id"])
PY
}

extract_id_from_mutate_file() {
  local stdout_file="$1"
  "$PYTHON_BIN" - "$stdout_file" <<'PY' || return 1
import json, pathlib, sys
raw = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8").strip()
if not raw:
    sys.exit(0)
try:
    parsed = json.loads(raw)
except Exception:
    sys.exit(0)
if isinstance(parsed, dict) and isinstance(parsed.get("id"), str) and parsed["id"].strip():
    print(parsed["id"].strip())
PY
}

ensure_folder() {
  local name="$1"
  local parent_id="$2"
  local ls_file="$3"
  gdrive_ls_json_to_file "$parent_id" "$ls_file" || return 1
  local existing
  existing="$(find_folder_in_ls_file "$ls_file" "$name")" || return 1
  if [[ -n "$existing" ]]; then
    echo "$existing"
    return 0
  fi
  if [[ "$DRY_RUN" -eq 1 ]]; then
    echo "[DRY-RUN] Would create Drive folder '${name}' under parent '${parent_id}'" >&2
    echo ""
    return 0
  fi
  local mkdir_file="${ls_file}.mkdir"
  "$GDRIVE_BIN" mutate mkdir "$name" --parent "$parent_id" --json > "$mkdir_file" || return 1
  local created_id
  created_id="$(extract_id_from_mutate_file "$mkdir_file")" || return 1
  if [[ -z "$created_id" ]]; then
    gdrive_ls_json_to_file "$parent_id" "$ls_file" || return 1
    created_id="$(find_folder_in_ls_file "$ls_file" "$name")" || return 1
  fi
  if [[ -z "$created_id" ]]; then
    local search_file="${ls_file}.search"
    "$GDRIVE_BIN" readonly search --parent-id "$parent_id" --name-exact "$name" --type folder --json > "$search_file" || return 1
    created_id="$(find_folder_in_ls_file "$search_file" "$name")" || return 1
  fi
  if [[ -z "$created_id" ]]; then
    die "failed to resolve Drive folder ID after creating '${name}' under '${parent_id}'"
  fi
  echo "$created_id"
}

resolve_repo_key() {
  local repo_folder_id="$1"
  local origin_url=""
  origin_url="$(git -C "$REPO_PATH" config --get remote.origin.url 2>/dev/null || true)"
  "$PYTHON_BIN" - "$REPO_KEY_OPT" "$DRIVE_IDS_FILE" "$repo_folder_id" "$DRIVE_REPO_SAFE" "$origin_url" <<'PY' || return 1
import json, pathlib, re, sys
explicit_key, ids_file, repo_folder_id, drive_repo_safe, origin_url = sys.argv[1:6]
if explicit_key:
    if explicit_key == "root":
        sys.stderr.write("ERROR: repo_key cannot be reserved top-level key 'root'\n")
        sys.exit(1)
    print(explicit_key)
    sys.exit(0)
data = {}
ids_path = pathlib.Path(ids_file)
if ids_path.exists():
    loaded = json.loads(ids_path.read_text(encoding="utf-8"))
    if isinstance(loaded, dict):
        data = loaded
        # Loop 1: authoritative Drive folder ID match
        if repo_folder_id:
            for k, v in data.items():
                if k != "root" and isinstance(v, dict) and v.get("folder") == repo_folder_id:
                    print(k)
                    sys.exit(0)
        # Loop 2: effective Drive folder name match + folder-ID non-conflict guard
        for k, v in data.items():
            if k != "root" and isinstance(v, dict):
                existing_folder = v.get("folder") or ""
                effective_name = v.get("drive_folder_name") or k.replace("/", "-")
                if effective_name == drive_repo_safe and (
                    not repo_folder_id or not existing_folder or existing_folder == repo_folder_id
                ):
                    print(k)
                    sys.exit(0)
# Origin fallback: only adopt owner/repo when its canonical '-' name matches drive_repo_safe
if origin_url.strip():
    m = re.search(
        r'(?:github\.com[:/]|[^@/\s]+@[^:/\s]+:|https?://[^/\s]+/)([^/\s]+/[^/\s]+?)(?:\.git)?/?$',
        origin_url.strip(),
    )
    if m:
        candidate = m.group(1)
        if candidate != "root" and candidate.replace("/", "-") == drive_repo_safe:
            existing = data.get(candidate)
            if existing is None:
                print(candidate)
                sys.exit(0)
            if isinstance(existing, dict):
                existing_folder = existing.get("folder") or ""
                effective_name = existing.get("drive_folder_name") or candidate.replace("/", "-")
                if effective_name == drive_repo_safe and (
                    not repo_folder_id or not existing_folder or existing_folder == repo_folder_id
                ):
                    print(candidate)
                    sys.exit(0)
# Final fallback: drive_repo_safe (never overwrite reserved key or entry bound to another folder)
if drive_repo_safe == "root":
    sys.stderr.write(
        "ERROR: resolved repo_key cannot be reserved top-level key 'root' "
        "(pass --repo-key <owner/repo> explicitly)\n"
    )
    sys.exit(1)
existing_fb = data.get(drive_repo_safe)
if existing_fb is not None:
    if not isinstance(existing_fb, dict):
        sys.stderr.write(
            f"ERROR: fallback repo_key '{drive_repo_safe}' collides with non-repo key in {ids_file}; "
            "pass --repo-key <owner/repo> explicitly\n"
        )
        sys.exit(1)
    fb_folder = existing_fb.get("folder") or ""
    fb_name = existing_fb.get("drive_folder_name") or drive_repo_safe
    if fb_name != drive_repo_safe or (repo_folder_id and fb_folder and fb_folder != repo_folder_id):
        sys.stderr.write(
            f"ERROR: fallback repo_key '{drive_repo_safe}' in {ids_file} is already bound to a different "
            f"Drive folder (folder={fb_folder!r}, drive_folder_name={fb_name!r}); "
            "pass --repo-key <owner/repo> explicitly to avoid clobbering it\n"
        )
        sys.exit(1)
print(drive_repo_safe)
PY
}

# Resolve remote repo folder, derive & validate REPO_KEY and legacy dir containment before creating branch folder
REPO_FOLDER_ID="$(ensure_folder "$DRIVE_REPO_SAFE" "$DRIVE_ROOT_ID" "$META_DIR/ls_root.json")" || exit 1
REPO_KEY="$(resolve_repo_key "$REPO_FOLDER_ID")" || exit 1
validate_repo_key "$REPO_KEY"

LEGACY_REPO_DIR="${PATCHES_ROOT}/${REPO_KEY//\//__}"
LEGACY_BRANCH_DIR="${LEGACY_REPO_DIR}/${BRANCH//\//__}"
verify_strict_containment "LEGACY_REPO_DIR" "$PATCHES_ROOT" "$LEGACY_REPO_DIR"
verify_strict_containment "LEGACY_BRANCH_DIR" "$PATCHES_ROOT" "$LEGACY_BRANCH_DIR"

BRANCH_FOLDER_ID=""
if [[ -n "$REPO_FOLDER_ID" ]]; then
  BRANCH_FOLDER_ID="$(ensure_folder "$BRANCH_SAFE" "$REPO_FOLDER_ID" "$META_DIR/ls_repo.json")" || exit 1
fi

# Generate deterministic README.md inside STAGE_DIR (reading file-backed lists)
"$PYTHON_BIN" - "$STAGE_DIR" "$REPO_KEY" "$BRANCH" "$BASE_REF" "$BASE_SHA" "$HEAD_SHA" \
  "$META_DIR/manifests.json" "$META_DIR/patches.json" <<'PY'
import json, pathlib, sys
stage_dir = pathlib.Path(sys.argv[1])
repo_key, branch, base_ref, base_sha, head_sha = sys.argv[2:7]
manifests = json.loads(pathlib.Path(sys.argv[7]).read_text(encoding="utf-8"))
patch_names = json.loads(pathlib.Path(sys.argv[8]).read_text(encoding="utf-8"))

lines = [
    f"# {repo_key} — `{branch}`",
    "",
    f"- **Repository:** `{repo_key}`",
    f"- **Branch:** `{branch}`",
    f"- **Base (`{base_ref}`):** `{base_sha}`",
    f"- **Head:** `{head_sha}`",
    f"- **Patch count:** {len(patch_names)}",
]

if manifests:
    lines.append("- **Manifests:**")
    for m in manifests:
        lines.append(f"  - `{m}`")

lines.append("- **Patches (apply in numbered order):**")
if patch_names:
    for idx, pname in enumerate(patch_names, start=1):
        lines.append(f"  {idx}. `{pname}`")
else:
    lines.append("  *(none — 0 commits ahead of base)*")

lines.extend([
    "",
    "## Apply locally",
    "",
    "```bash",
    f"git checkout -b {branch} {base_sha}",
])
if patch_names:
    lines.append("git am *.patch")
else:
    lines.append("# No patches to apply (branch matches base)")
lines.append("```")
lines.append("")

(stage_dir / "README.md").write_text("\n".join(lines), encoding="utf-8")
PY

# Fetch existing remote items inside branch folder into file (never argv!)
REMOTE_LS_FILE="$META_DIR/remote_ls.json"
if [[ -n "$BRANCH_FOLDER_ID" ]]; then
  gdrive_ls_json_to_file "$BRANCH_FOLDER_ID" "$REMOTE_LS_FILE" || exit 1
else
  printf '[]\n' > "$REMOTE_LS_FILE"
fi

# Build deterministic sync plan + NUL-delimited actions.bin synchronously via Python
PLAN_FILE="$META_DIR/plan.json"
ACTIONS_BIN="$META_DIR/actions.bin"
"$PYTHON_BIN" - "$REMOTE_LS_FILE" "$META_DIR/patches.json" "$META_DIR/manifests.json" \
  "$NO_PRUNE" "$PLAN_FILE" "$ACTIONS_BIN" <<'PY'
import json, pathlib, sys

remote_items = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
patch_names = json.loads(pathlib.Path(sys.argv[2]).read_text(encoding="utf-8"))
manifests = json.loads(pathlib.Path(sys.argv[3]).read_text(encoding="utf-8"))
no_prune = int(sys.argv[4])
plan_path = pathlib.Path(sys.argv[5])
actions_bin_path = pathlib.Path(sys.argv[6])

FOLDER_MIME = "application/vnd.google-apps.folder"
remote_files = [
    it for it in remote_items
    if isinstance(it, dict)
    and it.get("mimeType") != FOLDER_MIME
    and isinstance(it.get("id"), str)
    and isinstance(it.get("name"), str)
]
remote_folders = [
    it for it in remote_items
    if isinstance(it, dict) and it.get("mimeType") == FOLDER_MIME
]

by_name = {}
for it in remote_files:
    by_name.setdefault(it["name"], []).append(it)
for grp in by_name.values():
    grp.sort(key=lambda x: (x.get("modifiedTime", ""), x.get("id", "")), reverse=True)

expected_patch_names = set(patch_names)

def upsert_action(name, rel_path, mime):
    grp = by_name.get(name, [])
    if grp:
        return {"action": "UPDATE", "id": grp[0]["id"], "rel_path": rel_path, "mime": mime, "name": name}
    return {"action": "UPLOAD", "id": "", "rel_path": rel_path, "mime": mime, "name": name}

actions = []
# 1. All *.patch files first
for pname in patch_names:
    actions.append(upsert_action(pname, pname, "text/x-patch"))

# 2. Stale & duplicate *.patch TRASH actions (AFTER uploads succeed)
trash_actions = []
if not no_prune:
    for name, grp in by_name.items():
        if not name.endswith(".patch"):
            continue
        if name not in expected_patch_names:
            for item in grp:
                trash_actions.append({"action": "TRASH", "id": item["id"], "rel_path": "", "mime": "", "name": name})
        elif len(grp) > 1:
            for dup in grp[1:]:
                trash_actions.append({"action": "TRASH", "id": dup["id"], "rel_path": "", "mime": "", "name": name})
trash_actions.sort(key=lambda a: (a["name"], a["id"]))
actions.extend(trash_actions)

# 3. Staged manifests
manifest_mimes = {
    "PR_SERIES_MANIFEST.md": "text/markdown",
    "PR_SERIES_MANIFEST.json": "application/json",
}
for m in manifests:
    actions.append(upsert_action(m, m, manifest_mimes[m]))

# 4. README.md last
actions.append(upsert_action("README.md", "README.md", "text/markdown"))

managed_names = expected_patch_names | set(manifests) | {"README.md"}
preserved_files = sorted(
    it["name"] for it in remote_files
    if it["name"] not in managed_names and not it["name"].endswith(".patch")
)
preserved_folders = sorted(
    it.get("name", "") for it in remote_folders if isinstance(it.get("name"), str)
)

plan = {
    "actions": actions,
    "preserved_files": preserved_files,
    "preserved_folders": preserved_folders,
    "trash_count": len(trash_actions),
}
plan_path.write_text(json.dumps(plan), encoding="utf-8")

with actions_bin_path.open("wb") as out:
    for act in actions:
        for field in (act["action"], act["id"], act["rel_path"], act["mime"], act["name"]):
            if "\x00" in field:
                raise ValueError(f"NUL byte not allowed in Drive action field: {field!r}")
            out.write(field.encode("utf-8") + b"\0")
PY

if [[ "$DRY_RUN" -eq 1 ]]; then
  "$PYTHON_BIN" - "$PLAN_FILE" "$OUT_DIR" "$DRIVE_IDS_FILE" "$REPO_KEY" "$BRANCH" \
    "$DRIVE_REPO_SAFE" "$REPO_FOLDER_ID" "$BRANCH_SAFE" "$BRANCH_FOLDER_ID" \
    "$PATCH_COUNT" "$META_DIR/manifest_sources.json" <<'PY'
import json, pathlib, sys

plan = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
out_dir, ids_file, repo_key, branch = sys.argv[2:6]
drive_repo_safe, repo_folder_id, branch_safe, branch_folder_id = sys.argv[6:10]
patch_count = int(sys.argv[10])
manifest_sources = json.loads(pathlib.Path(sys.argv[11]).read_text(encoding="utf-8"))

print(f"[DRY-RUN] Sync plan for {repo_key} ({branch}):")
print(f"  Local staging target : {out_dir}")
print(f"  Patch count          : {patch_count}")
if manifest_sources:
    print(f"  Manifests            : {', '.join(manifest_sources)}")
else:
    print("  Manifests            : (none found)")
print(f"  Remote repo folder   : {drive_repo_safe} ({'existing ' + repo_folder_id if repo_folder_id else 'would create'})")
print(f"  Remote branch folder : {branch_safe} ({'existing ' + branch_folder_id if branch_folder_id else 'would create'})")
print("  Planned Drive actions:")
for act in plan["actions"]:
    if act["action"] == "UPLOAD":
        print(f"    - UPLOAD {act['name']} ({act['mime']})")
    elif act["action"] == "UPDATE":
        print(f"    - UPDATE {act['name']} (id={act['id']}, {act['mime']})")
    elif act["action"] == "TRASH":
        print(f"    - TRASH stale patch {act['name']} (id={act['id']})")
if plan["preserved_files"]:
    print(f"  Preserved non-patch remote files   : {', '.join(plan['preserved_files'])}")
if plan["preserved_folders"]:
    print(f"  Preserved remote subfolders        : {', '.join(plan['preserved_folders'])}")
print(f"  Would update drive-ids.json : {ids_file} (repo_key={repo_key}, branch={branch})")
PY
  if is_safe_distinct_legacy_branch "$OUT_DIR" "$LEGACY_REPO_DIR" "$LEGACY_BRANCH_DIR"; then
    echo "  [DRY-RUN] Note: legacy staging dir exists at ${LEGACY_BRANCH_DIR} (canonical: ${OUT_DIR})."
  fi
  exit 0
fi

# ============================================================================
# Live Sync Execution
# ============================================================================

# 1. Populate local OUT_DIR cleanly from validated STAGE_DIR
mkdir -p -- "$(dirname "$OUT_DIR")"
rm -rf -- "$OUT_DIR"
mkdir -p -- "$OUT_DIR"
cp -a -- "$STAGE_DIR/." "$OUT_DIR/"

# 2. Execute Drive plan safely from pre-generated file (zero process substitution, zero MAX_ARG_STRLEN)
TRASHED_COUNT=0
while IFS= read -r -d '' act_type && \
      IFS= read -r -d '' act_id && \
      IFS= read -r -d '' act_rel && \
      IFS= read -r -d '' act_mime && \
      IFS= read -r -d '' act_name; do
  case "$act_type" in
    UPLOAD)
      "$GDRIVE_BIN" mutate upload "${OUT_DIR}/${act_rel}" --parent "$BRANCH_FOLDER_ID" --mime-type "$act_mime" >/dev/null
      ;;
    UPDATE)
      "$GDRIVE_BIN" mutate update "$act_id" "${OUT_DIR}/${act_rel}" --mime-type "$act_mime" >/dev/null
      ;;
    TRASH)
      "$GDRIVE_BIN" mutate trash "$act_id" >/dev/null
      TRASHED_COUNT=$((TRASHED_COUNT + 1))
      ;;
    *)
      die "unknown planned action: $act_type"
      ;;
  esac
done < "$ACTIONS_BIN"

# 3. Post-sync verification & final remote ID extraction (file-backed)
FINAL_LS_FILE="$META_DIR/final_ls.json"
FINAL_IDS_FILE="$META_DIR/final_ids.json"
gdrive_ls_json_to_file "$BRANCH_FOLDER_ID" "$FINAL_LS_FILE" || exit 1

"$PYTHON_BIN" - "$FINAL_LS_FILE" "$NO_PRUNE" "$META_DIR/patches.json" "$FINAL_IDS_FILE" <<'PY'
import collections, json, pathlib, sys

items = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
no_prune = int(sys.argv[2])
local_patch_names = json.loads(pathlib.Path(sys.argv[3]).read_text(encoding="utf-8"))
out_path = pathlib.Path(sys.argv[4])
FOLDER_MIME = "application/vnd.google-apps.folder"

non_folders = [
    it for it in items
    if isinstance(it, dict)
    and it.get("mimeType") != FOLDER_MIME
    and isinstance(it.get("name"), str)
    and isinstance(it.get("id"), str)
]

remote_patch_names = [it["name"] for it in non_folders if it["name"].endswith(".patch")]
if not no_prune:
    if collections.Counter(remote_patch_names) != collections.Counter(local_patch_names):
        sys.stderr.write(
            "ERROR: post-sync remote *.patch parity mismatch!\n"
            f"  local : {sorted(local_patch_names)}\n"
            f"  remote: {sorted(remote_patch_names)}\n"
        )
        sys.exit(1)

by_name = {}
for it in non_folders:
    by_name.setdefault(it["name"], []).append(it)
for grp in by_name.values():
    grp.sort(key=lambda x: (x.get("modifiedTime", ""), x.get("id", "")), reverse=True)

readme_id = by_name["README.md"][0]["id"] if "README.md" in by_name else ""
manifests = {}
for m in ("PR_SERIES_MANIFEST.md", "PR_SERIES_MANIFEST.json"):
    if m in by_name:
        manifests[m] = by_name[m][0]["id"]

out_path.write_text(
    json.dumps({
        "readme_id": readme_id,
        "manifests": manifests,
        "patches": sorted(local_patch_names),
    }),
    encoding="utf-8",
)
PY

# 4. Atomically update drive-ids.json preserving all existing keys/branches
"$PYTHON_BIN" - "$DRIVE_IDS_FILE" "$DRIVE_ROOT_ID" "$REPO_KEY" "$REPO_FOLDER_ID" \
  "$DRIVE_REPO_SAFE" "$BRANCH" "$BRANCH_FOLDER_ID" "$BRANCH_SAFE" "$OUT_DIR" \
  "$BASE_REF" "$BASE_SHA" "$HEAD_SHA" "$FINAL_IDS_FILE" "${SYNC_NOW_UTC:-}" <<'PY'
import datetime, json, os, pathlib, sys, tempfile

(
    ids_file,
    root_id,
    repo_key,
    repo_folder_id,
    drive_repo_safe,
    branch,
    branch_folder_id,
    branch_safe,
    out_dir,
    base_ref,
    base_sha,
    head_sha,
    final_ids_file,
    sync_now_override,
) = sys.argv[1:15]

final_info = json.loads(pathlib.Path(final_ids_file).read_text(encoding="utf-8"))
now_utc = (
    sync_now_override.strip()
    if sync_now_override.strip()
    else datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
)

ids_path = pathlib.Path(ids_file)
ids_path.parent.mkdir(parents=True, exist_ok=True)
if ids_path.exists():
    data = json.loads(ids_path.read_text(encoding="utf-8"))
else:
    data = {}

if repo_key == "root":
    sys.stderr.write("ERROR: refusing to overwrite reserved top-level key 'root' in drive-ids.json\n")
    sys.exit(1)
data["root"] = root_id
repo_entry = data.get(repo_key)
if not isinstance(repo_entry, dict):
    repo_entry = {}
repo_entry["folder"] = repo_folder_id
repo_entry["drive_folder_name"] = drive_repo_safe

branches = repo_entry.get("branches")
if not isinstance(branches, dict):
    branches = {}
branches[branch] = branch_folder_id
repo_entry["branches"] = branches

branch_meta = repo_entry.get("branch_meta")
if not isinstance(branch_meta, dict):
    branch_meta = {}
branch_meta[branch] = {
    "folder": branch_folder_id,
    "drive_folder_name": branch_safe,
    "local_dir": out_dir,
    "base_ref": base_ref,
    "base_sha": base_sha,
    "head_sha": head_sha,
    "patch_count": len(final_info["patches"]),
    "patches": final_info["patches"],
    "readme_id": final_info["readme_id"],
    "manifests": final_info["manifests"],
    "last_synced_at": now_utc,
}
repo_entry["branch_meta"] = branch_meta
data[repo_key] = repo_entry

fd, tmp_path = tempfile.mkstemp(
    dir=str(ids_path.parent),
    prefix=".drive-ids.",
    suffix=".tmp",
)
try:
    with os.fdopen(fd, "w", encoding="utf-8") as fh:
        json.dump(data, fh, indent=2)
        fh.write("\n")
        fh.flush()
        os.fsync(fh.fileno())
    os.chmod(tmp_path, 0o644)
    os.replace(tmp_path, str(ids_path))
except Exception:
    try:
        os.unlink(tmp_path)
    except OSError:
        pass
    raise
PY

# 5. Handle legacy `__` staging directories safely (strict containment + symlink/alias guards)
if is_safe_distinct_legacy_branch "$OUT_DIR" "$LEGACY_REPO_DIR" "$LEGACY_BRANCH_DIR"; then
  if [[ "$CLEANUP_LEGACY" -eq 1 ]]; then
    verify_strict_containment "LEGACY_BRANCH_DIR" "$PATCHES_ROOT" "$LEGACY_BRANCH_DIR"
    verify_strict_containment "LEGACY_REPO_DIR" "$PATCHES_ROOT" "$LEGACY_REPO_DIR"
    rm -rf -- "$LEGACY_BRANCH_DIR"
    if [[ ! -L "$LEGACY_REPO_DIR" && "$LEGACY_REPO_DIR" != "$OUT_REPO_DIR" && ! "$LEGACY_REPO_DIR" -ef "$OUT_REPO_DIR" ]]; then
      rmdir -- "$LEGACY_REPO_DIR" 2>/dev/null || true
    fi
    echo "Cleaned up legacy staging dir: ${LEGACY_BRANCH_DIR}"
  else
    echo "Note: legacy staging dir exists at ${LEGACY_BRANCH_DIR}; canonical dir is ${OUT_DIR} (pass --cleanup-legacy to remove)."
  fi
elif [[ "$CLEANUP_LEGACY" -eq 1 && "$LEGACY_BRANCH_DIR" != "$OUT_DIR" ]] \
     && [[ -L "$LEGACY_REPO_DIR" || -L "$LEGACY_BRANCH_DIR" || "$LEGACY_BRANCH_DIR" -ef "$OUT_DIR" ]]; then
  echo "Skipping legacy cleanup: ${LEGACY_BRANCH_DIR} traverses a symlink or aliases canonical ${OUT_DIR}"
fi

# 6. Print final summary + Drive URL
BRANCH_URL="$("$GDRIVE_BIN" readonly url "$BRANCH_FOLDER_ID")" || exit 1
MANIFEST_SUMMARY="none"
if [[ ${#STAGED_MANIFESTS[@]} -gt 0 ]]; then
  MANIFEST_SUMMARY="$(IFS=', '; echo "${STAGED_MANIFESTS[*]}")"
fi
echo "Synced ${BRANCH} (${PATCH_COUNT} patches, ${TRASHED_COUNT} stale trashed, manifests: ${MANIFEST_SUMMARY}) to ${BRANCH_URL}"
