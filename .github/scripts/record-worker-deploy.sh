#!/usr/bin/env bash
# Record a cf-worker versions release in pm-stack/platform/workers.json
# and push the record commit to main (#14941 pipeline; retry per #15041).
#
# The record job of cf-worker-versions-release.yml used to write the
# record, commit, and push exactly once. Parallel releases of different
# Workers (an expected use of the parameterized workflow) raced on that
# push: the loser was rejected with a stale-ref error ("cannot lock ref
# 'refs/heads/main': is at X but expected Y") and its record commit was
# lost, leaving workers.json without that Worker's deploy record until
# a manual re-dispatch. The per-Worker concurrency group serializes
# releases of the same Worker, never the record pushes across Workers.
#
# This script keeps the deploy itself untouched and makes only the
# record-commit path race-safe: on a rejected push it fetches current
# main, resets this job's disposable checkout onto it, re-applies the
# (idempotent) record write, re-commits, and retries — bounded attempts
# with jittered backoff. If every attempt fails it exits 1 with the
# last push error on stderr, so the job fails visibly instead of
# silently losing the record.
#
# Command-line contract (#3352): this script takes NO arguments; any
# argument is a usage error (exit 2) raised before any git, network, or
# file operation. All configuration arrives by environment:
#   WORKER             (required) workers.json entry name to update
#   DEPLOYED_COMMIT    (required) full commit SHA the release deployed
#   WORKFLOW           (default cf-worker-versions-release.yml) workflow
#                      that deployed this Worker (a file name, not a path)
#   WORKERS_JSON        (default pm-stack/platform/workers.json)
#   WORKERS_MATRIX_JSON (default deploy/workers-migration-matrix.json;
#                        synced atomically when present, or required if set)
#   REMOTE              (default origin)
#   TARGET_BRANCH       (default main)
#   MAX_ATTEMPTS        (default 8) bounded push attempts, integer >= 1
#   RETRY_BASE_SECONDS  (default 2) backoff base; per-attempt delay is
#                       attempt * base plus up to 5s of jitter
#
# The caller must run this in a disposable checkout dedicated to the
# record commit: a retry performs `git reset --hard` onto the fetched
# target branch.
set -euo pipefail
# Caller-set git redirection variables would make every git call below
# operate on some other tree than the intended checkout (#24094, the
# #24071 pattern).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

usage() {
  echo "usage: record-worker-deploy.sh (no arguments; configure via WORKER and DEPLOYED_COMMIT env)" >&2
}

if [ "$#" -ne 0 ]; then
  echo "record-worker-deploy: unexpected argument: $1" >&2
  usage
  exit 2
fi

WORKER="${WORKER:-}"
DEPLOYED_COMMIT="${DEPLOYED_COMMIT:-}"
# Defaults apply only when unset: an explicitly empty value is a
# configuration error, never a silent default.
WORKFLOW="${WORKFLOW-cf-worker-versions-release.yml}"
WORKERS_JSON="${WORKERS_JSON-pm-stack/platform/workers.json}"
WORKERS_MATRIX_EXPLICIT="${WORKERS_MATRIX_JSON+1}"
WORKERS_MATRIX_JSON="${WORKERS_MATRIX_JSON-deploy/workers-migration-matrix.json}"
REMOTE="${REMOTE-origin}"
TARGET_BRANCH="${TARGET_BRANCH-main}"
MAX_ATTEMPTS="${MAX_ATTEMPTS-8}"
RETRY_BASE_SECONDS="${RETRY_BASE_SECONDS-2}"
for env_name in WORKFLOW WORKERS_JSON WORKERS_MATRIX_JSON REMOTE TARGET_BRANCH MAX_ATTEMPTS RETRY_BASE_SECONDS; do
  if [ -z "${!env_name}" ]; then
    echo "record-worker-deploy: $env_name must not be empty" >&2
    usage
    exit 2
  fi
done

if [ -z "$WORKER" ]; then
  echo "record-worker-deploy: WORKER is required" >&2
  usage
  exit 2
fi
# WORKER / REMOTE / TARGET_BRANCH are interpolated into git argv and
# refspecs (#23784): an option-like REMOTE reaches `git push` as an
# option (--receive-pack/--exec are command-execution spellings), and
# a misshapen branch corrupts the fetch/push refspecs. Validate all
# three before any git or file operation, like WORKFLOW above.
if ! [[ $WORKER =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]; then
  echo "record-worker-deploy: WORKER must be a worker name (got '${WORKER}')" >&2
  usage
  exit 2
fi
if ! [[ $REMOTE =~ ^[A-Za-z0-9][A-Za-z0-9._/-]*$ ]] || [[ $REMOTE == *".."* ]]; then
  echo "record-worker-deploy: REMOTE must be a remote name (got '${REMOTE}')" >&2
  usage
  exit 2
fi
if ! [[ $TARGET_BRANCH =~ ^[A-Za-z0-9][A-Za-z0-9._/-]*$ ]] || [[ $TARGET_BRANCH == *".."* || $TARGET_BRANCH == */ || $TARGET_BRANCH == *.lock ]]; then
  echo "record-worker-deploy: TARGET_BRANCH must be a branch name (got '${TARGET_BRANCH}')" >&2
  usage
  exit 2
fi
if ! [[ $DEPLOYED_COMMIT =~ ^[0-9a-f]{7,64}$ ]]; then
  echo "record-worker-deploy: DEPLOYED_COMMIT must be a hex commit SHA (got '${DEPLOYED_COMMIT}')" >&2
  usage
  exit 2
fi
if ! [[ $WORKFLOW =~ ^[A-Za-z0-9][A-Za-z0-9._-]*\.ya?ml$ ]]; then
  echo "record-worker-deploy: WORKFLOW must be a workflow file name (got '${WORKFLOW}')" >&2
  usage
  exit 2
fi
if ! [[ $MAX_ATTEMPTS =~ ^[0-9]{1,3}$ ]] || [ "$((10#$MAX_ATTEMPTS))" -lt 1 ]; then
  echo "record-worker-deploy: MAX_ATTEMPTS must be an integer between 1 and 999 (got '${MAX_ATTEMPTS}')" >&2
  usage
  exit 2
fi
MAX_ATTEMPTS="$((10#$MAX_ATTEMPTS))"
if ! [[ $RETRY_BASE_SECONDS =~ ^[0-9]{1,4}$ ]]; then
  echo "record-worker-deploy: RETRY_BASE_SECONDS must be an integer between 0 and 9999 (got '${RETRY_BASE_SECONDS}')" >&2
  usage
  exit 2
fi
RETRY_BASE_SECONDS="$((10#$RETRY_BASE_SECONDS))"
# WORKERS_JSON must name the tracked registry inside this checkout
# (#24042): a symlinked path (or a symlinked parent component) is
# followed by the write, so the record lands outside the repo while
# `git diff` on the symlink blob stays quiet and the script exits 0
# claiming the deploy is already recorded. Absolute and `..` paths
# write outside the checkout the same way, before `git add` can
# refuse them. Refuse all of these before any git or file operation.
check_repo_relative_no_symlink() {
  local label="$1"
  local value="$2"
  case "$value" in
  /* | .. | ../* | */.. | */../*)
    echo "record-worker-deploy: $label must be a repo-relative path without '..': $value" >&2
    usage
    exit 2
    ;;
  esac
  local prefix=""
  local rest="$value"
  local part=""
  while [ -n "$rest" ]; do
    case "$rest" in
    */*)
      part="${rest%%/*}"
      rest="${rest#*/}"
      ;;
    *)
      part="$rest"
      rest=""
      ;;
    esac
    if [ -n "$prefix" ]; then
      prefix="$prefix/$part"
    else
      prefix="$part"
    fi
    if [ -L "$prefix" ]; then
      echo "record-worker-deploy: $label must not traverse a symlink: $prefix" >&2
      usage
      exit 2
    fi
  done
}

check_repo_relative_no_symlink "WORKERS_JSON" "$WORKERS_JSON"
if [ ! -f "$WORKERS_JSON" ] || [ ! -r "$WORKERS_JSON" ]; then
  echo "record-worker-deploy: WORKERS_JSON is not a readable regular file: $WORKERS_JSON" >&2
  usage
  exit 2
fi

check_repo_relative_no_symlink "WORKERS_MATRIX_JSON" "$WORKERS_MATRIX_JSON"
matrix_active=0
if [ -e "$WORKERS_MATRIX_JSON" ]; then
  if [ ! -f "$WORKERS_MATRIX_JSON" ] || [ ! -r "$WORKERS_MATRIX_JSON" ]; then
    echo "record-worker-deploy: WORKERS_MATRIX_JSON is not a readable regular file: $WORKERS_MATRIX_JSON" >&2
    usage
    exit 2
  fi
  matrix_active=1
elif [ -n "$WORKERS_MATRIX_EXPLICIT" ]; then
  echo "record-worker-deploy: WORKERS_MATRIX_JSON is not a readable regular file: $WORKERS_MATRIX_JSON" >&2
  usage
  exit 2
fi

# The record write itself: identical transformation to the one the
# workflow ran inline before #15041. Idempotent — re-applying it onto a
# newer workers.json sets the same three fields for this Worker, and
# mirrors last_deployed_commit into deploy/workers-migration-matrix.json
# when present so deploy/test_workers_matrix.py stays in parity.
write_record() {
  WORKER="$WORKER" DEPLOYED_COMMIT="$DEPLOYED_COMMIT" WORKFLOW="$WORKFLOW" \
    WORKERS_JSON="$WORKERS_JSON" WORKERS_MATRIX_JSON="$WORKERS_MATRIX_JSON" \
    MATRIX_ACTIVE="$matrix_active" \
    python3 - <<'PY'
import json, os, re, sys

WORKERS_JSON_ALIAS_INV = {
    "atlas-search": "atlas-search-worker",
    "id-launchpad": "id-launchpad-worker",
    "mcpx": "mcpx-worker",
}

path = os.environ["WORKERS_JSON"]
try:
    with open(path) as fh:
        data = json.load(fh)
    workers = data["workers"]
    if not isinstance(workers, list):
        raise ValueError("workers is not a list")
except Exception as exc:
    print(f"record-worker-deploy: cannot parse {path}: {exc}", file=sys.stderr)
    sys.exit(1)
worker = os.environ["WORKER"]
deployed = os.environ["DEPLOYED_COMMIT"]
matches = [
    entry
    for entry in workers
    if isinstance(entry, dict) and entry.get("name") == worker
]
if not matches:
    raise SystemExit(f"worker not in workers.json: {worker}")
if len(matches) > 1:
    # Duplicate entries (#23784): updating only the first would leave
    # a stale second copy certifying a different deploy. Refuse
    # before any write so the registry disagreement is fixed first.
    raise SystemExit(
        f"duplicate entries for worker {worker} in {path}: "
        f"{len(matches)} entries share the name; refusing to record"
    )
matches[0]["deploy"] = "actions"
matches[0]["workflow"] = os.environ["WORKFLOW"]
matches[0]["lastDeployedCommit"] = deployed
with open(path, "w") as fh:
    json.dump(data, fh, indent=2)
    fh.write("\n")

if os.environ.get("MATRIX_ACTIVE") == "1":
    mpath = os.environ["WORKERS_MATRIX_JSON"]
    try:
        with open(mpath) as fh:
            mraw = fh.read()
        mdata = json.loads(mraw)
        units = mdata["units"]
        if not isinstance(units, list):
            raise ValueError("units is not a list")
    except Exception as exc:
        print(f"record-worker-deploy: cannot parse {mpath}: {exc}", file=sys.stderr)
        sys.exit(1)
    unit_id = WORKERS_JSON_ALIAS_INV.get(worker, worker)
    umatches = [
        entry
        for entry in units
        if isinstance(entry, dict) and entry.get("unit_id") == unit_id
    ]
    if len(umatches) > 1:
        raise SystemExit(
            f"duplicate entries for unit_id {unit_id} in {mpath}: "
            f"{len(umatches)} entries share the unit_id; refusing to record"
        )
    if umatches:
        old = umatches[0].get("last_deployed_commit")
        if old != deployed:
            old_pat = "null" if old is None else f'"{re.escape(str(old))}"'
            pat = re.compile(
                rf'("unit_id":\s*"{re.escape(unit_id)}"[^{{}}]*?"last_deployed_commit":\s*){old_pat}',
                re.S,
            )
            new_mraw, count = pat.subn(rf'\1"{deployed}"', mraw, count=1)
            if count != 1:
                raise SystemExit(
                    f"could not surgically update last_deployed_commit for {unit_id} in {mpath}"
                )
            with open(mpath, "w") as fh:
                fh.write(new_mraw)
PY
}

git config user.name >/dev/null 2>&1 ||
  git config user.name "github-actions[bot]"
git config user.email >/dev/null 2>&1 ||
  git config user.email "41898282+github-actions[bot]@users.noreply.github.com"

last_push_error=""
attempt=1
while [ "$attempt" -le "$MAX_ATTEMPTS" ]; do
  if [ "$attempt" -gt 1 ]; then
    # A competing record push landed first. Rebase by construction:
    # reset this disposable checkout onto current main and re-apply
    # the record write there, so the retry commit is a fast-forward.
    git fetch "$REMOTE" "+refs/heads/${TARGET_BRANCH}:refs/record-worker-deploy/base"
    git reset --hard refs/record-worker-deploy/base >/dev/null
  fi
  tracked_paths=("$WORKERS_JSON")
  if [ "$matrix_active" -eq 1 ] && [ -f "$WORKERS_MATRIX_JSON" ]; then
    tracked_paths+=("$WORKERS_MATRIX_JSON")
  fi
  write_record
  if git diff --quiet -- "${tracked_paths[@]}"; then
    echo "workers.json already records this deploy." >>"${GITHUB_STEP_SUMMARY:-/dev/null}"
    echo "record-worker-deploy: $WORKERS_JSON already records $WORKER at $DEPLOYED_COMMIT; nothing to push."
    exit 0
  fi
  git add "${tracked_paths[@]}"
  git commit -q -m "cf-worker release: record $WORKER at ${DEPLOYED_COMMIT:0:12} (#14941)"
  push_log="$(mktemp)" || push_log=""
  if [ -z "$push_log" ] || [ ! -f "$push_log" ]; then
    echo "record-worker-deploy: mktemp failed for push log" >&2
    exit 1
  fi
  if git push "$REMOTE" "HEAD:${TARGET_BRANCH}" 2>"$push_log"; then
    cat "$push_log" >&2 || true
    rm -f "$push_log"
    echo "Recorded $WORKER at ${DEPLOYED_COMMIT:0:12} in workers.json (attempt $attempt)." >>"${GITHUB_STEP_SUMMARY:-/dev/null}"
    echo "record-worker-deploy: recorded $WORKER at $DEPLOYED_COMMIT on attempt $attempt."
    exit 0
  fi
  last_push_error="$(cat "$push_log")"
  rm -f "$push_log"
  if [ "$attempt" -lt "$MAX_ATTEMPTS" ]; then
    delay=$((attempt * RETRY_BASE_SECONDS + RANDOM % 6))
    echo "record-worker-deploy: push attempt $attempt for $WORKER rejected; retrying in ${delay}s after fetching current $TARGET_BRANCH." >&2
    if [ "$delay" -gt 0 ]; then
      sleep "$delay"
    fi
  fi
  attempt=$((attempt + 1))
done

echo "record-worker-deploy: FAILED to record $WORKER at $DEPLOYED_COMMIT after $MAX_ATTEMPTS attempts; the deploy itself succeeded but workers.json was not updated." >&2
echo "record-worker-deploy: last push error:" >&2
printf '%s\n' "$last_push_error" >&2
echo "Record push for $WORKER at ${DEPLOYED_COMMIT:0:12} failed after $MAX_ATTEMPTS attempts; workers.json was not updated. Last push error: $last_push_error" >>"${GITHUB_STEP_SUMMARY:-/dev/null}"
exit 1
