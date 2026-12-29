#!/usr/bin/env bash
# mcpx seed collector (#1953, fix for #23263).
#
# Scoops the `test-seed` artifacts that mcpx runs upload (#1949) into
# pkgs/mcpx/testdata/seeds/v1 — one file per seed — and opens or updates
# ONE PR (bot/seeds) with the batch.
#
# Two properties the original inline workflow version got wrong:
#  - Enumeration paginates the workflow-runs API instead of stopping at
#    `gh run list --limit 200`, so eligible runs beyond the newest 200
#    are still collected while their artifacts live (90-day retention).
#    Paging stops as soon as a page's oldest run predates the retention
#    window, so reruns stay bounded; a page cap is the backstop.
#  - The update bases the batch on the existing bot/seeds branch (merged
#    with main) instead of rebuilding it from origin/main, so a record
#    collected by an earlier batch survives even when it is outside the
#    current run query / artifact window. Collecting after the checkout
#    also means the already-stored skip sees records on bot/seeds.
#
# Invoked by .github/workflows/mcpx-seed-collector.yml. `gh` must be on
# PATH and authenticated (GITHUB_TOKEN in the workflow). Tests stub `gh`
# on PATH; see scripts/tests/test_mcpx_seed_collector.py.
set -euo pipefail

# Strip caller git-redirection env (#24143): inherited GIT_DIR etc.
# would redirect config/fetch/checkout/merge/add/commit/push to a
# decoy repo/index instead of the workflow checkout.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

# Diagnostics %q-quote env/artifact-derived values (#24205): a
# newline-bearing value must not forge log/workflow-command lines.
# Fail-closed argument/env contract (#23853): this script checkouts,
# merges, commits and force-pushes, so the whole command line and the
# collector env must be accounted for before any mutation. A zero or
# garbled page cap must never enumerate nothing and report success.
if [ "$#" -ne 0 ]; then
  echo "usage: bash scripts/mcpx-seed-collector.sh" >&2
  exit 2
fi
for var in SEED_COLLECTOR_STORE SEED_COLLECTOR_BRANCH \
  SEED_COLLECTOR_RETENTION_DAYS SEED_COLLECTOR_MAX_PAGES; do
  if [ "${!var+x}" = x ] && [ -z "${!var}" ]; then
    echo "$var is set but empty" >&2
    exit 2
  fi
done
repo="${GITHUB_REPOSITORY:-}"
[ -n "$repo" ] || {
  echo "GITHUB_REPOSITORY is not set" >&2
  exit 2
}
store="${SEED_COLLECTOR_STORE:-pkgs/mcpx/testdata/seeds/v1}"
branch="${SEED_COLLECTOR_BRANCH:-bot/seeds}"
retention_days="${SEED_COLLECTOR_RETENTION_DAYS:-90}"
max_pages="${SEED_COLLECTOR_MAX_PAGES:-50}"
for pair in "SEED_COLLECTOR_RETENTION_DAYS:$retention_days" \
  "SEED_COLLECTOR_MAX_PAGES:$max_pages"; do
  value="${pair#*:}"
  if ! [[ $value =~ ^0*[1-9][0-9]*$ ]]; then
    printf '%s must be a positive integer, got: %q\n' "${pair%%:*}" "$value" >&2
    exit 2
  fi
done
# Bounded ranges (#23952): an arbitrarily long digit string overflows
# the page-loop arithmetic / wraps the retention cutoff instead of
# refusing. Normalize leading zeroes, then bound by digit length so
# the comparison itself cannot overflow.
bounded_positive() { # value max
  local v="$1"
  while [[ ${#v} -gt 1 && ${v:0:1} == 0 ]]; do v="${v#0}"; done
  [[ ${#v} -le ${#2} ]] && ((10#$v <= $2))
}
if ! bounded_positive "$retention_days" 3650; then
  printf 'SEED_COLLECTOR_RETENTION_DAYS must be at most 3650, got: %q\n' "$retention_days" >&2
  exit 2
fi
if ! bounded_positive "$max_pages" 1000; then
  printf 'SEED_COLLECTOR_MAX_PAGES must be at most 1000, got: %q\n' "$max_pages" >&2
  exit 2
fi
# The branch is a git operand, not a refspec (#23952): a colon shape
# force-pushes onto another ref, a leading dash parses as an option,
# and the default branch itself must never be the collector branch.
if ! [[ $branch =~ ^[A-Za-z0-9][A-Za-z0-9._/-]*$ ]] ||
  [[ $branch == *".."* || $branch == *"//"* ||
    $branch == */ || $branch == *.lock ||
    $branch == main || $branch == master || $branch == HEAD ]]; then
  printf 'SEED_COLLECTOR_BRANCH must be a plain non-default branch name, got: %q\n' "$branch" >&2
  exit 2
fi
# The store is a repo-relative path and a git pathspec (#23952):
# absolute, traversing, option-like, or pathspec-magic values would
# stage/commit outside the seed store.
if ! [[ $store =~ ^[A-Za-z0-9._][A-Za-z0-9._/-]*$ ]] ||
  [[ $store == *".."* || $store == *"//"* || $store == */ ||
    $store == . || $store == ./* ]]; then
  printf 'SEED_COLLECTOR_STORE must be a normalized repo-relative path, got: %q\n' "$store" >&2
  exit 2
fi
# The repository is interpolated into gh api URLs (#23952): only an
# exact owner/name shape may steer those calls.
if ! [[ $repo =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] ||
  [[ $repo == ./* || $repo == ../* || $repo == */. || $repo == */.. ]]; then
  printf 'GITHUB_REPOSITORY must be an owner/name pair, got: %q\n' "$repo" >&2
  exit 2
fi
work="$(mktemp -d)"
if [[ -z $work || ! -d $work ]]; then
  echo "mktemp -d failed; refusing to collect" >&2
  exit 2
fi
trap 'rm -rf "$work"' EXIT

git config user.name "github-actions[bot]"
git config user.email "41898282+github-actions[bot]@users.noreply.github.com"

# Base the batch on the existing collector branch when there is one,
# merged with main so merged records flow in and unmerged records stay.
git fetch origin main
git fetch origin "$branch" 2>/dev/null || true
if git show-ref --verify --quiet "refs/remotes/origin/$branch"; then
  git checkout -B "$branch" "origin/$branch"
  git merge --no-edit -X theirs origin/main
else
  git checkout -B "$branch" origin/main
fi

# Completed runs of the mcpx workflow, newest first, fully paginated.
# The keep rules are #1953's "Which seeds are kept": main-branch push
# runs, the run that validated a PR's merge, and every failing seed
# from anywhere.
cutoff="$(date -u -d "$retention_days days ago" +%Y-%m-%dT%H:%M:%SZ)"
: >"$work/runs.jsonl"
page=1
while [ "$page" -le "$max_pages" ]; do
  gh api "repos/$repo/actions/workflows/mcpx.yml/runs?status=completed&per_page=100&page=$page" \
    --jq '.workflow_runs[] | {databaseId:.id, headSha:.head_sha, headBranch:.head_branch, event:.event, conclusion:.conclusion, url:.html_url, createdAt:.created_at}' \
    >"$work/page.jsonl"
  count="$(wc -l <"$work/page.jsonl")"
  [ "$count" -gt 0 ] || break
  cat "$work/page.jsonl" >>"$work/runs.jsonl"
  oldest="$(tail -n 1 "$work/page.jsonl" | jq -r .createdAt)"
  # Runs arrive newest first; once the page's oldest run predates the
  # artifact-retention window, older pages hold nothing collectable.
  if [[ $oldest < $cutoff ]]; then
    echo "page $page: oldest run $oldest predates $cutoff; stopping"
    break
  fi
  page=$((page + 1))
done
echo "enumerated $(wc -l <"$work/runs.jsonl") completed runs"

while read -r run; do
  id="$(jq -r .databaseId <<<"$run")"
  sha="$(jq -r .headSha <<<"$run")"
  branch_name="$(jq -r .headBranch <<<"$run")"
  event="$(jq -r .event <<<"$run")"
  conclusion="$(jq -r .conclusion <<<"$run")"

  keep=0
  [ "$conclusion" = "failure" ] && keep=1
  if [ "$event" = "push" ] && [ "$branch_name" = "main" ]; then keep=1; fi
  if [ "$event" = "pull_request" ]; then
    # Merge validation: a completed run on the head commit of a PR
    # that has since merged.
    merged="$(gh api "repos/$repo/commits/$sha/pulls" \
      --jq "[.[] | select(.merged_at != null and .head.sha == \"$sha\")] | length" 2>/dev/null || echo 0)"
    [ "$merged" -gt 0 ] && keep=1
  fi
  [ "$keep" = 1 ] || continue

  # Graceful no-op per run: no artifact (minting is #1949 and may not
  # have landed, or the run predates it) is a skip, never a failed
  # collector.
  if ! gh run download "$id" --name test-seed --dir "$work/dl-$id" 2>/dev/null; then
    echo "run $id: no test-seed artifact; skipping"
    continue
  fi
  seedfile="$(find "$work/dl-$id" -name seed.json -print -quit)"
  [ -n "$seedfile" ] || {
    echo "run $id: artifact holds no seed.json; skipping"
    continue
  }

  seed="$(jq -r '.seed // empty' "$seedfile")"
  [ -n "$seed" ] || {
    echo "run $id: seed.json names no seed; skipping"
    continue
  }
  # The seedstore guard (TestEveryStoredSeedIsValid) accepts only
  # canonical UUIDv7 ids; a run dispatched with a hand-written seed
  # name must not land a record that breaks the mcpx build.
  if ! [[ $seed =~ ^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$ ]]; then
    printf 'run %s: seed %q is not a canonical UUIDv7; skipping\n' "$id" "$seed"
    continue
  fi
  date="$(jq -r '.date // empty' "$seedfile")"
  [ -n "$date" ] || date="$(jq -r .createdAt <<<"$run" | cut -c1-10)"
  # Same reasoning as the seed-id check above: a misshapen date would
  # land a record under garbage YYYY/MM components with an invalid
  # date field, breaking the seedstore guard for the whole batch.
  if ! [[ $date =~ ^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])$ ]]; then
    printf 'run %s: seed date %q is not YYYY-MM-DD; skipping\n' "$id" "$date"
    continue
  fi
  # Shape is not validity (#23952): February 30 / April 31 match the
  # regex but land a record whose date field the seedstore guard
  # rejects, breaking the whole batch. Require a real calendar date.
  date_year=$((10#${date:0:4}))
  date_month=$((10#${date:5:2}))
  date_day=$((10#${date:8:2}))
  case "$date_month" in
  4 | 6 | 9 | 11) date_max_day=30 ;;
  2)
    if (((date_year % 4 == 0 && date_year % 100 != 0) || date_year % 400 == 0)); then
      date_max_day=29
    else
      date_max_day=28
    fi
    ;;
  *) date_max_day=31 ;;
  esac
  if ((date_day > date_max_day)); then
    echo "run $id: seed date $date is not a real calendar date; skipping"
    continue
  fi
  path="$store/${date:0:4}/${date:5:2}/$seed.json"
  if [ -f "$path" ]; then
    echo "run $id: seed $seed already stored; skipping"
    continue
  fi

  # `attempt` is the run's latest attempt number (gh has no
  # `attemptCount` field); default 1 so an old run without one still
  # yields a valid record instead of failing the batch.
  # A completed run can disappear temporarily from the Actions API while
  # the run list and artifact endpoint still answer. Retry transient
  # metadata failures a few times, then skip this run so one bad API
  # response cannot abort collection for every other run.
  attempt=""
  for attempt_try in 1 2 3; do
    if attempt="$(gh run view "$id" --json attempt --jq '.attempt // 1' 2>/dev/null)" &&
      [[ $attempt =~ ^[1-9][0-9]*$ ]]; then
      break
    fi
    attempt=""
    if [ "$attempt_try" -lt 3 ]; then sleep "$attempt_try"; fi
  done
  if [ -z "$attempt" ]; then
    echo "run $id: could not fetch attempt metadata after 3 tries; skipping"
    continue
  fi
  mkdir -p "$(dirname "$path")"
  jq -cn \
    --arg seed "$seed" \
    --arg commit "$sha" \
    --arg ref "refs/heads/$branch_name" \
    --arg event "$event" \
    --arg run "$(jq -r .url <<<"$run")" \
    --argjson attempt "$attempt" \
    --arg result "$conclusion" \
    --arg derivation "$(jq -r '.derivation // "v1"' "$seedfile")" \
    --arg generators "$(jq -r '.generators // ""' "$seedfile")" \
    --arg date "$date" \
    '{seed:$seed, commit:$commit, ref:$ref, event:$event, run:$run, attempt:$attempt, result:$result, derivation:$derivation, generators:$generators, date:$date}' \
    >"$path"
  echo "run $id: stored seed $seed"
done <"$work/runs.jsonl"

if [ -z "$(git status --porcelain -- "$store")" ]; then
  echo "No new seeds; nothing to do."
  exit 0
fi

# One PR per batch, updated in place on later batches: the branch is
# collector-owned, so it is force-pushed with lease, and an open PR
# simply picks up the new head.
git add -- "$store"
git commit -m "chore(mcpx): collect run seeds [skip ci]"
git push --force-with-lease origin "$branch"
if [ -z "$(gh pr list --head "$branch" --state open --json number --jq '.[0].number')" ]; then
  gh pr create --head "$branch" --base main \
    --title "chore(mcpx): collected run seeds [skip ci]" \
    --body 'Seed records collected by the mcpx-seed-collector workflow (#1953) from `test-seed` run artifacts (#1949). One file per seed under `pkgs/mcpx/testdata/seeds/v1`; the seedstore guard test validates every record. Data only — no code changes.'
else
  echo "bot/seeds PR already open; it now carries the new batch."
fi
