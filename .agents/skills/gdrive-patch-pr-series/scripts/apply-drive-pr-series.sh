#!/usr/bin/env bash
# Consumer / Integrator script for the `gdrive-patch-pr-series` workflow.
#
# Downloads a synced Google Drive branch folder read-only (`gdrive readonly`),
# verifies PR_SERIES_MANIFEST.json + numbered patch integrity (`0001..NNNN`),
# replays patches cleanly via `git am --3way` in an isolated worktree or PR
# branches, and optionally pushes branches and opens/updates stacked GitHub PRs
# via `gh`.
#
# Usage:
#   apply-drive-pr-series.sh [OPTIONS] --folder-id <DRIVE_FOLDER_ID> --repo <REPO_PATH>
set -euo pipefail
shopt -s inherit_errexit

usage() {
  cat <<'EOF'
Usage:
  apply-drive-pr-series.sh [OPTIONS] --folder-id <ID> --repo <REPO_PATH>

Required:
  --folder-id <ID>        Google Drive branch folder ID containing 0001..NNNN patches
                          and PR_SERIES_MANIFEST.json (or pass --local-dir <DIR>)
  --repo <PATH>           Path to local Git repository clone (must have base_sha or origin)

Optional Input Alternative:
  --local-dir <DIR>       Use an already-downloaded local patch directory instead of gdrive

Modes:
  --verify-only           Download read-only, validate manifest/patches, replay in an
                          ephemeral detached worktree via `git am --3way`, and clean up.
                          Makes ZERO changes to local branches or GitHub.
  --pr <PR-ID>            Apply a specific PR (e.g. PR-01). Repeatable.
  --all-prs               Apply every PR in DAG order from PR_SERIES_MANIFEST.json.
  --mode single-branch    Replay all patches sequentially onto one branch (--branch <name>).
  --branch <NAME>         Target branch name for --mode single-branch (default: manifest.branch).

Execution & Publishing Controls:
  --base <REF>            Override base ref (default: manifest.base_sha if present, else origin/main)
  --run-verify            Run each PR's `verification_commands` after applying its patches
  --push                  Push created PR branch(es) with `git push --force-with-lease -u origin`
  --open-prs              Create or update stacked GitHub PRs via `gh pr create` / `gh pr edit`
                          (implies --push unless --dry-run is set)
  --draft                 Open newly created GitHub PRs as drafts
  -n, --dry-run           Download & verify read-only, then print planned git/gh actions
                          without creating branches, pushing, or modifying GitHub.
  -h, --help              Show this help text and exit 0.

Environment overrides:
  GDRIVE_BIN              gdrive CLI binary (default: gdrive)
  GH_BIN                  gh CLI binary (default: gh)
EOF
}

die() {
  echo "ERROR: $*" >&2
  exit 1
}

GDRIVE_BIN="${GDRIVE_BIN:-gdrive}"
GH_BIN="${GH_BIN:-gh}"

FOLDER_ID=""
LOCAL_DIR=""
REPO_PATH=""
MODE="stacked"
VERIFY_ONLY=0
ALL_PRS=0
SINGLE_BRANCH=""
BASE_OVERRIDE=""
RUN_VERIFY=0
DO_PUSH=0
DO_OPEN_PRS=0
DRAFT_FLAG=0
DRY_RUN=0
SELECTED_PRS=()

while [[ $# -gt 0 ]]; do
  case "$1" in
  --folder-id)
    FOLDER_ID="${2:-}"
    shift 2
    ;;
  --folder-id=*)
    FOLDER_ID="${1#*=}"
    shift
    ;;
  --local-dir)
    LOCAL_DIR="${2:-}"
    shift 2
    ;;
  --local-dir=*)
    LOCAL_DIR="${1#*=}"
    shift
    ;;
  --repo)
    REPO_PATH="${2:-}"
    shift 2
    ;;
  --repo=*)
    REPO_PATH="${1#*=}"
    shift
    ;;
  --verify-only)
    VERIFY_ONLY=1
    shift
    ;;
  --pr)
    SELECTED_PRS+=("${2:-}")
    shift 2
    ;;
  --pr=*)
    SELECTED_PRS+=("${1#*=}")
    shift
    ;;
  --all-prs)
    ALL_PRS=1
    shift
    ;;
  --mode)
    MODE="${2:-}"
    shift 2
    ;;
  --mode=*)
    MODE="${1#*=}"
    shift
    ;;
  --branch)
    SINGLE_BRANCH="${2:-}"
    shift 2
    ;;
  --branch=*)
    SINGLE_BRANCH="${1#*=}"
    shift
    ;;
  --base)
    BASE_OVERRIDE="${2:-}"
    shift 2
    ;;
  --base=*)
    BASE_OVERRIDE="${1#*=}"
    shift
    ;;
  --run-verify)
    RUN_VERIFY=1
    shift
    ;;
  --push)
    DO_PUSH=1
    shift
    ;;
  --open-prs)
    DO_OPEN_PRS=1
    shift
    ;;
  --draft)
    DRAFT_FLAG=1
    shift
    ;;
  -n | --dry-run)
    DRY_RUN=1
    shift
    ;;
  -h | --help)
    usage
    exit 0
    ;;
  *) die "Unknown argument: $1 (use --help)" ;;
  esac
done

[[ -n $REPO_PATH ]] || die "--repo <PATH> is required"
[[ -d "$REPO_PATH/.git" || -f "$REPO_PATH/.git" ]] || die "Not a git repository: $REPO_PATH"
[[ -n $FOLDER_ID || -n $LOCAL_DIR ]] || die "Specify either --folder-id <ID> or --local-dir <DIR>"
[[ -z $FOLDER_ID || -z $LOCAL_DIR ]] || die "Specify only one of --folder-id or --local-dir"
[[ $MODE == "stacked" || $MODE == "single-branch" ]] || die "--mode must be stacked or single-branch"
if [[ $DO_OPEN_PRS -eq 1 && $DRY_RUN -eq 0 ]]; then
  DO_PUSH=1
fi

command -v python3 >/dev/null 2>&1 || die "python3 is required"
command -v git >/dev/null 2>&1 || die "git is required"

STAGING_DIR=""
WORKTREE_DIR=""
cleanup() {
  if [[ -n $WORKTREE_DIR && -d $WORKTREE_DIR ]]; then
    git -C "$REPO_PATH" worktree remove --force "$WORKTREE_DIR" >/dev/null 2>&1 || rm -rf "$WORKTREE_DIR"
  fi
  if [[ -n $STAGING_DIR && -d $STAGING_DIR ]]; then
    rm -rf "$STAGING_DIR"
  fi
}
trap cleanup EXIT

PATCH_DIR=""
if [[ -n $LOCAL_DIR ]]; then
  [[ -d $LOCAL_DIR ]] || die "Local dir does not exist: $LOCAL_DIR"
  PATCH_DIR="$LOCAL_DIR"
else
  command -v "$GDRIVE_BIN" >/dev/null 2>&1 || die "$GDRIVE_BIN not found on PATH"
  STAGING_DIR="$(mktemp -d -t drive-pr-series-XXXXXX)"
  PATCH_DIR="$STAGING_DIR"
  echo "[1/4] Listing Google Drive folder $FOLDER_ID (read-only)..."
  LISTING_JSON="$STAGING_DIR/_listing.json"
  "$GDRIVE_BIN" readonly ls "$FOLDER_ID" --max 0 --json >"$LISTING_JSON"

  python3 - "$LISTING_JSON" "$STAGING_DIR" "$GDRIVE_BIN" <<'PY'
import json, os, subprocess, sys

listing_path, out_dir, gdrive_bin = sys.argv[1:4]
raw = json.load(open(listing_path, "r", encoding="utf-8"))
files = raw if isinstance(raw, list) else raw.get("files", raw.get("items", []))

wanted = []
for f in files:
    name = f.get("name", "")
    fid = f.get("id", "")
    if not name or not fid:
        continue
    if name.endswith(".patch") or name in (
        "PR_SERIES_MANIFEST.json",
        "PR_SERIES_MANIFEST.md",
        "README.md",
        "MERGE_LEDGER.json",
    ):
        wanted.append((name, fid))

wanted.sort(key=lambda x: x[0])
if not wanted:
    sys.exit("ERROR: Drive folder contains no .patch files or PR_SERIES_MANIFEST.json")

print(f"Downloading {len(wanted)} file(s) from Drive (read-only)...")
for name, fid in wanted:
    dest = os.path.join(out_dir, name)
    subprocess.check_call(
        [gdrive_bin, "readonly", "download", fid, "--out", dest],
        stdout=subprocess.DEVNULL,
    )
PY
fi

echo "[2/4] Validating PR_SERIES_MANIFEST.json and numbered patch integrity..."
PLAN_JSON="$(mktemp -t drive-pr-plan-XXXXXX.json)"
trap 'rm -f "$PLAN_JSON"; cleanup' EXIT

python3 - "$PATCH_DIR" "$PLAN_JSON" <<'PY'
import json, os, re, sys

patch_dir, plan_out = sys.argv[1:3]
manifest_path = os.path.join(patch_dir, "PR_SERIES_MANIFEST.json")
if not os.path.isfile(manifest_path):
    sys.exit(f"ERROR: Missing PR_SERIES_MANIFEST.json in {patch_dir}")

manifest = json.load(open(manifest_path, "r", encoding="utf-8"))
if manifest.get("schema_version") != 1:
    sys.exit(f"ERROR: Unsupported schema_version: {manifest.get('schema_version')}")

prs = manifest.get("prs", [])
if not isinstance(prs, list) or not prs:
    sys.exit("ERROR: Manifest prs[] is empty")

patch_files = sorted(f for f in os.listdir(patch_dir) if f.endswith(".patch"))
total_commits = manifest.get("total_commits")
if len(patch_files) != total_commits:
    sys.exit(f"ERROR: Expected {total_commits} patch files, found {len(patch_files)}")

seen_prs = set()
expected_start = 1
all_patch_paths = []
pr_plans = []

for idx, pr in enumerate(prs, start=1):
    pid = pr.get("id")
    if pr.get("order") != idx or pid != f"PR-{idx:02d}":
        sys.exit(f"ERROR: Out-of-order PR at index {idx}: {pid}")
    for dep in pr.get("dependencies", []):
        if dep not in seen_prs:
            sys.exit(f"ERROR: {pid} depends on unknown/forward PR {dep}")
    p_start = pr.get("patch_start")
    p_end = pr.get("patch_end")
    if p_start != expected_start or p_end < p_start:
        sys.exit(f"ERROR: Non-contiguous range in {pid}: {p_start}..{p_end} (expected start {expected_start})")
    commits = pr.get("commits", [])
    if len(commits) != (p_end - p_start + 1):
        sys.exit(f"ERROR: {pid} commit list length mismatch")
    pr_patches = []
    for j, c in enumerate(commits):
        gidx = p_start + j
        pname = c.get("patch", "")
        if not pname.startswith(f"{gidx:04d}-"):
            sys.exit(f"ERROR: Patch #{gidx} filename {pname!r} does not start with {gidx:04d}-")
        full = os.path.join(patch_dir, pname)
        if not os.path.isfile(full):
            sys.exit(f"ERROR: Missing patch file {pname}")
        first_line = open(full, "r", encoding="utf-8", errors="replace").readline().strip()
        m = re.match(r"^From ([0-9a-f]{40})\b", first_line)
        if not m:
            sys.exit(f"ERROR: Patch {pname} missing mbox 'From <40-hex>' header")
        mbox_sha = m.group(1)
        expected_sha = c.get("sha")
        if expected_sha != "SELF" and mbox_sha != expected_sha:
            sys.exit(f"ERROR: Patch {pname} SHA {mbox_sha} != manifest {expected_sha}")
        pr_patches.append(full)
        all_patch_paths.append(full)
    seen_prs.add(pid)
    expected_start = p_end + 1
    pr_plans.append({
        "id": pid,
        "branch_slug": pr["branch_slug"],
        "title": pr["title"],
        "description": pr["description"],
        "labels": pr.get("labels", []),
        "dependencies": pr.get("dependencies", []),
        "issues": pr.get("issues", {"fixes": [], "refs": []}),
        "verification_commands": pr.get("verification_commands", []),
        "patches": pr_patches,
    })

if expected_start - 1 != total_commits:
    sys.exit(f"ERROR: Manifest PRs end at {expected_start - 1}, total_commits={total_commits}")

plan = {
    "repository": manifest.get("repository"),
    "branch": manifest.get("branch"),
    "base_ref": manifest.get("base_ref", "main"),
    "base_sha": manifest.get("base_sha"),
    "total_commits": total_commits,
    "all_patches": all_patch_paths,
    "prs": pr_plans,
}
with open(plan_out, "w", encoding="utf-8") as f:
    json.dump(plan, f, indent=2)

print(f"VERIFIED: {len(pr_plans)} PRs, {total_commits} contiguous patches, DAG & mbox SHAs valid.")
PY

BASE_REF="$BASE_OVERRIDE"
if [[ -z $BASE_REF ]]; then
  BASE_SHA="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["base_sha"] or "")' "$PLAN_JSON")"
  if [[ -n $BASE_SHA ]] && git -C "$REPO_PATH" cat-file -e "${BASE_SHA}^{commit}" 2>/dev/null; then
    BASE_REF="$BASE_SHA"
  else
    BASE_REF="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["base_ref"])' "$PLAN_JSON")"
  fi
fi
git -C "$REPO_PATH" rev-parse --verify "${BASE_REF}^{commit}" >/dev/null 2>&1 ||
  die "Base ref '$BASE_REF' not found in $REPO_PATH (run git fetch origin first)"

if [[ $VERIFY_ONLY -eq 1 ]]; then
  echo "[3/4] Running isolated read-only git am --3way replay onto $BASE_REF..."
  WORKTREE_DIR="$(mktemp -d -t drive-pr-wt-XXXXXX)"
  rmdir "$WORKTREE_DIR"
  git -C "$REPO_PATH" worktree add --detach "$WORKTREE_DIR" "$BASE_REF" >/dev/null
  mapfile -t PATCHES < <(python3 -c 'import json,sys; [print(p) for p in json.load(open(sys.argv[1]))["all_patches"]]' "$PLAN_JSON")
  git -C "$WORKTREE_DIR" am --3way --keep-cr "${PATCHES[@]}" >/dev/null
  REPLAY_TREE="$(git -C "$WORKTREE_DIR" rev-parse 'HEAD^{tree}')"
  REPLAY_COUNT="$(git -C "$WORKTREE_DIR" rev-list --count "${BASE_REF}..HEAD")"
  echo "[4/4] PASS: Cleanly replayed $REPLAY_COUNT/$REPLAY_COUNT patches (tree $REPLAY_TREE). Zero local branches modified."
  exit 0
fi

if [[ $MODE == "single-branch" ]]; then
  TARGET_BRANCH="${SINGLE_BRANCH:-$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["branch"] or "feat/drive-import")' "$PLAN_JSON")}"
  echo "[3/4] Single-branch mode: target=$TARGET_BRANCH base=$BASE_REF"
  if [[ $DRY_RUN -eq 1 ]]; then
    echo "DRY-RUN: git -C $REPO_PATH checkout -B $TARGET_BRANCH $BASE_REF"
    echo "DRY-RUN: git -C $REPO_PATH am --3way --keep-cr <all patches>"
    exit 0
  fi
  [[ -z "$(git -C "$REPO_PATH" status --porcelain)" ]] || die "Working tree in $REPO_PATH is dirty; commit or stash first"
  git -C "$REPO_PATH" checkout -B "$TARGET_BRANCH" "$BASE_REF"
  mapfile -t PATCHES < <(python3 -c 'import json,sys; [print(p) for p in json.load(open(sys.argv[1]))["all_patches"]]' "$PLAN_JSON")
  git -C "$REPO_PATH" am --3way --keep-cr "${PATCHES[@]}"
  echo "[4/4] Applied ${#PATCHES[@]} patches onto branch $TARGET_BRANCH."
  exit 0
fi

# Stacked PR mode
if [[ $ALL_PRS -eq 0 && ${#SELECTED_PRS[@]} -eq 0 ]]; then
  die "Specify --verify-only, --pr <PR-ID>, --all-prs, or --mode single-branch"
fi

echo "[3/4] Executing stacked PR plan (dry_run=$DRY_RUN, push=$DO_PUSH, open_prs=$DO_OPEN_PRS)..."
python3 - "$PLAN_JSON" "$REPO_PATH" "$BASE_REF" "$DRY_RUN" "$RUN_VERIFY" "$DO_PUSH" "$DO_OPEN_PRS" "$DRAFT_FLAG" "$GH_BIN" "$ALL_PRS" "${SELECTED_PRS[@]}" <<'PY'
import json, subprocess, sys

(
    plan_path, repo, base_ref, dry_run_s, run_verify_s,
    do_push_s, do_open_prs_s, draft_s, gh_bin, all_prs_s, *selected_list
) = sys.argv[1:]

dry_run = dry_run_s == "1"
run_verify = run_verify_s == "1"
do_push = do_push_s == "1"
do_open_prs = do_open_prs_s == "1"
draft = draft_s == "1"
all_prs = all_prs_s == "1"

plan = json.load(open(plan_path, "r", encoding="utf-8"))
prs_by_id = {p["id"]: p for p in plan["prs"]}

# Expand transitive dependencies for selected PRs so stacked branches exist in DAG order
wanted = []
seen = set()
def add_with_deps(pid):
    if pid in seen:
        return
    if pid not in prs_by_id:
        sys.exit(f"ERROR: Unknown PR ID {pid}")
    for dep in prs_by_id[pid]["dependencies"]:
        add_with_deps(dep)
    seen.add(pid)
    wanted.append(prs_by_id[pid])

if all_prs:
    for p in plan["prs"]:
        add_with_deps(p["id"])
else:
    for pid in selected_list:
        add_with_deps(pid)

if not dry_run:
    dirty = subprocess.check_output(["git", "-C", repo, "status", "--porcelain"], text=True).strip()
    if dirty:
        sys.exit(f"ERROR: Working tree in {repo} is dirty; commit or stash before applying PR branches.")

def run_cmd(cmd, cwd=repo):
    if dry_run:
        print("DRY-RUN:", " ".join(cmd))
        return ""
    return subprocess.check_output(cmd, cwd=cwd, text=True)

for pr in wanted:
    slug = pr["branch_slug"]
    deps = pr["dependencies"]
    if not deps:
        parent_branch = base_ref
        gh_base = plan.get("base_ref", "main")
    elif len(deps) == 1:
        parent_branch = prs_by_id[deps[0]]["branch_slug"]
        gh_base = parent_branch
    else:
        # Multi-parent DAG node: branch off the latest dependency in topological order
        parent_branch = prs_by_id[deps[-1]]["branch_slug"]
        gh_base = parent_branch
        print(f"NOTE: {pr['id']} depends on multiple PRs ({', '.join(deps)}); branching off {parent_branch} (wait for sibling merges before merging).")

    print(f"--- {pr['id']} ({slug}) base={parent_branch} patches={len(pr['patches'])} ---")
    run_cmd(["git", "-C", repo, "checkout", "-B", slug, parent_branch])
    run_cmd(["git", "-C", repo, "am", "--3way", "--keep-cr", *pr["patches"]])

    if run_verify:
        for vcmd in pr["verification_commands"]:
            if dry_run:
                print(f"DRY-RUN VERIFY: {vcmd}")
            else:
                subprocess.check_call(["bash", "-lc", vcmd], cwd=repo)

    if do_push:
        run_cmd(["git", "-C", repo, "push", "--force-with-lease", "-u", "origin", slug])

    if do_open_prs:
        fixes = [f"Fixes #{n}" for n in pr["issues"].get("fixes", [])]
        refs = [f"Refs #{n}" for n in pr["issues"].get("refs", [])]
        dep_line = f"Depends on: {', '.join(deps)}" if deps else "Depends on: none (base: main)"
        body = "\n\n".join(filter(None, [
            pr["description"],
            dep_line,
            "\n".join(fixes + refs),
            "### Verification\n" + "\n".join(f"- `{c}`" for c in pr["verification_commands"]),
        ]))
        cmd = [
            gh_bin, "pr", "create",
            "--head", slug,
            "--base", gh_base,
            "--title", pr["title"],
            "--body", body,
        ]
        for lbl in pr["labels"]:
            cmd.extend(["--label", lbl])
        if draft:
            cmd.append("--draft")
        if dry_run:
            print("DRY-RUN:", " ".join(cmd[:10]), "...")
        else:
            # Check if PR already exists for head branch
            existing = subprocess.check_output(
                [gh_bin, "pr", "list", "--head", slug, "--json", "number", "--jq", ".[0].number // empty"],
                cwd=repo,
                text=True,
            ).strip()
            if existing:
                subprocess.check_call(
                    [gh_bin, "pr", "edit", existing, "--base", gh_base, "--title", pr["title"], "--body", body],
                    cwd=repo,
                )
                print(f"Updated existing GitHub PR #{existing} for {pr['id']}")
            else:
                subprocess.check_call(cmd, cwd=repo)

print("[4/4] Stacked PR workflow complete.")
PY
