#!/usr/bin/env bash
# Release gate — refuse to publish from a SHA whose main-gate is not green.
#
# Phase 3 (#1782) step 7: publish/release workflows must not cut a release
# from a red main. This script is the shared check run by
# .github/workflows/goreleaser.yml and .github/workflows/mcpx-release.yml
# before anything publishes.
#
# The main-gate is the set of main-tier workflows watched by
# .github/workflows/main-broken.yml (its `workflow_run.workflows` list).
# Keep WATCHED_WORKFLOWS below in sync with that list: renaming a watched
# workflow requires updating BOTH files.
#
# Rule (fail closed; see .github/ci-policy.md "Release gate"):
#   1. The release SHA must be the current head of main. Tag pushes that
#      point anywhere else are refused — a tag on a stale or detached SHA
#      has no main-tier runs to judge it by.
#   2. Every watched workflow must report a completed `success` verdict,
#      judged by trigger class (verified against the workflow files on
#      main, 2026-11-13):
#      - Unfiltered push workflows (id): latest push-to-main run on the
#        exact release SHA. No fallback — an older run never judges
#        newer code.
#      - Path-filtered push workflows (mcpx, mcpx conformance, mcpx nix
#        build, go modules build, identity build, map build, id bench):
#        exact-SHA push run when one exists, else their latest push-to-main
#        run. A commit outside their paths legitimately never triggered
#        them; requiring an exact-SHA run would refuse every ordinary
#        component release. Residual risk: a path-filter gap (a commit
#        that should have triggered a watched workflow but did not) is
#        judged on an older run. Keep the path filters accurate.
#      Since 2026-11-16 (nightly main CI, ci-policy.md) no watched
#      workflow has a push trigger, so every one of them takes the
#      non-push rule below; the two push rules stay for any workflow
#      that regains a push trigger.
#      - Non-push workflows (schedule/workflow_dispatch only; all of the
#        watched set since 2026-11-16):
#        their latest completed run on main, of any event, whose head
#        SHA is the release SHA or an ancestor of it (decision on #1782,
#        2026-11-13, option (b) from issue note 6782949534). The judged
#        code is therefore always contained in the release. They have
#        no push runs at all, so the push rules above could never pass
#        them and every tag release would be refused permanently.
#      Missing (no runs at all), in-progress, or non-success verdicts
#      refuse the release.
#
# There is deliberately NO bypass flag on the tag path. The override path
# is procedural (fix forward on main, wait for green, re-tag; a genuine
# emergency needs a Drew decision recorded on #1782) — see ci-policy.md.
#
# Usage:
#   release-gate.sh [--audit] [SHA]
#     SHA defaults to $GITHUB_SHA, else `git rev-parse HEAD`.
#     --audit prints the verdict but always exits 0; diagnostic only,
#     never use it to authorize a publishing job.
#   release-gate.sh --self-test
#     No network. Checks argument handling and the verdict logic against
#     fixtures (exit 0 = all pass).
#
# Env: GH_REPO (default $GITHUB_REPOSITORY), GH_TOKEN, GITHUB_EVENT_NAME,
#      MAIN_BRANCH (default main). Requires the `gh` and `jq` CLIs.
set -euo pipefail
# A leaked caller environment could point the ancestor proof and the
# self-test's git fixtures at another repository (`-C` does not override
# GIT_DIR), so the verdict would judge a decoy's objects (#24248, the
# #24071 pattern).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

MAIN_BRANCH="${MAIN_BRANCH:-main}"

# Must match main-broken.yml `workflow_run.workflows` exactly.
WATCHED_WORKFLOWS=(
  "nix ci"
  "id"
  "mcpx"
  "mcpx conformance"
  "mcpx nix build"
  "go modules build"
  "identity build"
  "map build"
  "id bench"
  "pm-console nightly"
)

# Watched workflows whose push-to-main trigger is path-filtered (verified
# against the workflow files on main, 2026-11-13: mcpx.yml,
# mcpx-conformance.yml, mcpx-nixbuild.yml, go-modules-build.yml,
# identity-build.yml, map-build.yml, id-bench.yml — each is
# push: branches: [main] with a paths: filter). Only these may fall back
# to their latest push-to-main run when the release SHA has no run of
# their own: a commit outside their paths legitimately never triggered
# them. Every other push workflow must produce a push run on the exact
# release SHA — accepting an older run for an unfiltered workflow would
# let a release through on a verdict that predates the tagged code
# (CodeRabbit finding on PR #4636). Keep this list in sync with the
# push triggers.
PATH_FILTERED_WORKFLOWS=(
  # Empty since 2026-11-16: every watched workflow lost its push trigger
  # when main CI moved to a nightly schedule (ci-policy.md, "Nightly main
  # CI"), so all of them are judged as non-push workflows below.
)

is_path_filtered() {
  local candidate="$1" wf
  for wf in "${PATH_FILTERED_WORKFLOWS[@]}"; do
    [ "$wf" = "$candidate" ] && return 0
  done
  return 1
}

# Watched workflows with NO push trigger at all (verified against the
# workflow files on main, 2026-11-13: nix-ci.yml declares schedule +
# workflow_dispatch only). These can never produce a push run, on any
# SHA; they are judged by their latest completed run on main — any
# event — whose head SHA is the release SHA or an ancestor of it
# (decision on #1782, 2026-11-13, option (b)). Keep this list in sync
# with the workflow triggers: a workflow that gains a push trigger
# leaves this list (and joins the path-filtered list instead if that
# trigger is path-filtered).
NON_PUSH_WORKFLOWS=(
  "nix ci"
  # Push triggers removed 2026-11-16 (nightly main CI ruling): these now
  # run on schedule + workflow_dispatch only.
  "id"
  "mcpx"
  "mcpx conformance"
  "mcpx nix build"
  "go modules build"
  "identity build"
  "map build"
  "id bench"
  # Added for #14297 (PR #15029): pm-console-nightly.yml declares
  # schedule + workflow_dispatch only, so it is judged like nix ci.
  "pm-console nightly"
)

# Read the watched names from the authoritative workflow_run list. Keep
# this parser intentionally narrow: a formatting change in that YAML
# fails closed until the release gate is updated to match it.
# Symlink anchor (#24081): resolve the script file before anchoring
# any lookup to its tree, or a symlinked invocation judges against
# the decoy tree beside the symlink. Fail closed, named, when the
# script path cannot be resolved to a regular file.
script_self_path() {
  local resolved
  resolved="$(readlink -f "${BASH_SOURCE[0]}")" || resolved=""
  if [ -z "$resolved" ] || [ ! -f "$resolved" ]; then
    echo "release-gate: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
    return 1
  fi
  printf '%s\n' "$resolved"
}

main_broken_workflow_list() {
  local script_dir self_path
  self_path="$(script_self_path)" || return 1
  script_dir="$(dirname -- "$self_path")"
  awk '
    $0 == "  workflow_run:" { in_workflow=1; next }
    in_workflow && /^  [^ ]/ { in_workflow=0 }
    in_workflow && $0 == "    workflows:" { in_list=1; next }
    in_list && /^      - / {
      value=$0
      sub(/^      - /, "", value)
      sub(/^\"/, "", value)
      sub(/\"$/, "", value)
      print value
      next
    }
    in_list && /^    [^ ]/ { exit }
  ' "$script_dir/../workflows/main-broken.yml"
}

workflow_list_matches() {
  [ "$1" = "$2" ]
}

check_watched_workflow_sync() {
  local source watched
  source="$(main_broken_workflow_list)" || return 1
  [ -n "$source" ] || return 1
  watched="$(printf '%s\n' "${WATCHED_WORKFLOWS[@]}")"
  workflow_list_matches "$source" "$watched"
}

contains_workflow() {
  local wanted="$1" candidate
  shift
  for candidate in "$@"; do
    [ "$candidate" = "$wanted" ] && return 0
  done
  return 1
}

is_non_push() {
  local candidate="$1" wf
  for wf in "${NON_PUSH_WORKFLOWS[@]}"; do
    [ "$wf" = "$candidate" ] && return 0
  done
  return 1
}

# extract_watched_from_main_broken <path>
# Print the workflow names in main-broken.yml's
# `workflow_run.workflows` list, one per line. Pure text parsing
# (awk only, no network): the list is the indented "- \"name\"" block
# directly under `workflow_run:` / `workflows:`.
extract_watched_from_main_broken() {
  awk '
    /^  workflow_run:/ { in_wr = 1; next }
    in_wr && /^    workflows:/ { in_list = 1; next }
    in_list && /^      - / {
      line = $0
      sub(/^      - /, "", line)
      gsub(/"/, "", line)
      print line
      next
    }
    in_list { exit }
  ' "$1"
}

# watched_lists_match <path-to-main-broken.yml>
# Exit 0 only when that file's workflow_run.workflows list and
# WATCHED_WORKFLOWS name exactly the same set of workflows. This is
# the automated drift check for the invariant in the header above:
# the two lists are kept in sync by hand, so the self-test compares
# them and fails loud when they disagree (#20114).
watched_lists_match() {
  local expected actual
  expected="$(extract_watched_from_main_broken "$1" | sort)"
  actual="$(printf '%s\n' "${WATCHED_WORKFLOWS[@]}" | sort)"
  [ -n "$expected" ] && [ "$expected" = "$actual" ]
}

die() {
  echo "release-gate: error: $*" >&2
  exit 2
}
verdict_fail() { echo "release-gate: REFUSED: $*"; }
verdict_pass() { echo "release-gate: ALLOWED: $*"; }

# verdict_for_event <event> <release_sha> <main_sha>
# Pure logic for the head check; exit 0 = head OK, 1 = refused.
verdict_for_event() {
  [ "$2" = "$3" ] || return 1
  return 0
}

# verdict_for_conclusion <conclusion> <status>
# Pure logic for one workflow's latest run; exit 0 = green.
verdict_for_conclusion() {
  [ "$2" = "completed" ] && [ "$1" = "success" ]
}

# is_ancestor_or_equal <run_sha> <release_sha>
# Exit 0 when the run's SHA is the release SHA or provably an ancestor
# of it in the local checkout. The gate jobs checkout with
# fetch-depth: 0, so full history is present there. A SHA that cannot
# be proven — object missing locally — is NOT at-or-before: fail
# closed rather than judge a release on an unverifiable verdict.
is_ancestor_or_equal() {
  [ "$1" = "$2" ] && return 0
  git cat-file -e "$1^{commit}" 2>/dev/null || return 1
  git cat-file -e "$2^{commit}" 2>/dev/null || return 1
  git merge-base --is-ancestor "$1" "$2" 2>/dev/null
}

self_test() {
  local failures=0
  check() { # check <desc> <expected_exit> -- <args...>
    local desc="$1" expected="$2"
    shift 2
    [ "${1:-}" = "--" ] && shift
    local got=0
    "$@" >/dev/null 2>&1 || got=$?
    if [ "$got" = "$expected" ]; then
      echo "ok: $desc"
    else
      echo "NOT OK: $desc (expected exit $expected, got $got)"
      failures=$((failures + 1))
    fi
  }
  check "same SHA passes head check" 0 -- verdict_for_event push abc123 abc123
  check "stale SHA fails head check" 1 -- verdict_for_event push abc123 def456
  check "success/completed is green" 0 -- verdict_for_conclusion success completed
  check "failure/completed is red" 1 -- verdict_for_conclusion failure completed
  check "cancelled/completed is red" 1 -- verdict_for_conclusion cancelled completed
  check "skipped/completed is red" 1 -- verdict_for_conclusion skipped completed
  check "success/in_progress is red" 1 -- verdict_for_conclusion success in_progress
  check "empty conclusion is red" 1 -- verdict_for_conclusion "" completed
  check "WATCHED_WORKFLOWS matches main-broken.yml exactly" 0 -- check_watched_workflow_sync
  check "list comparator detects a missing workflow" 1 -- workflow_list_matches $'nix ci\npm-console nightly' $'nix ci'
  check "pm-console nightly is watched" 0 -- contains_workflow "pm-console nightly" "${WATCHED_WORKFLOWS[@]}"
  check "pm-console nightly uses the non-push rule" 0 -- contains_workflow "pm-console nightly" "${NON_PUSH_WORKFLOWS[@]}"

  # Exercise the full script against a tiny fake gh API. This proves that
  # failed/missing/pending runs refuse the SHA, that an all-green
  # current-main SHA passes, and that a workflow with no run on the SHA
  # falls back to its latest main run (green passes, red refuses) —
  # all without network access or publishing anything.
  local tmp
  # Guard the mktemp result before use (#24127): an empty result
  # would build fixtures root-relative / judge garbage.
  tmp="$(mktemp -d)" || tmp=""
  if [ -z "$tmp" ] || [ ! -d "$tmp" ]; then
    echo "release-gate self-test: mktemp -d failed" >&2
    return 1
  fi
  trap 'rm -rf "$tmp"' RETURN
  local self_script
  self_script="$(script_self_path)" || self_script=""
  if [ -z "$self_script" ]; then
    echo "release-gate self-test: cannot resolve script path" >&2
    return 1
  fi
  mkdir -p "$tmp/bin"
  cat >"$tmp/bin/gh" <<'FAKE_GH'
#!/usr/bin/env bash
set -euo pipefail
endpoint="${@: -1}"
case "$endpoint" in
  */branches/main)
    printf '{"commit":{"sha":"%s"}}\n' "${RELEASE_GATE_FAKE_MAIN_SHA:-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa}"
    ;;
  */actions/workflows\?per_page=100)
    if [ "${2:-}" != "--paginate" ] || [ "${3:-}" != "--slurp" ]; then
      echo "workflow listing must paginate and slurp all pages" >&2
      exit 8
    fi
    cat <<'JSON'
[{"total_count":10,"workflows":[{"id":1,"name":"nix ci"}]},{"total_count":10,"workflows":[{"id":2,"name":"id"},{"id":3,"name":"mcpx"},{"id":4,"name":"mcpx conformance"},{"id":5,"name":"mcpx nix build"},{"id":6,"name":"go modules build"},{"id":7,"name":"identity build"},{"id":8,"name":"map build"},{"id":9,"name":"id bench"},{"id":10,"name":"pm-console nightly"}]}]
JSON
    ;;
  */actions/workflows/*/runs\?*)
    id="${endpoint#*/actions/workflows/}"
    id="${id%%/*}"
    case "${GH_FIXTURE:-success}:$id" in
      failed:1)
        printf '{"workflow_runs":[{"head_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","conclusion":"failure","status":"completed","created_at":"2026-11-02T00:00:00Z","html_url":"https://example.invalid/run/1"}]}\n' ;;
      pending:1)
        printf '{"workflow_runs":[{"head_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","conclusion":null,"status":"in_progress","created_at":"2026-11-02T00:00:00Z","html_url":"https://example.invalid/run/1"}]}\n' ;;
      missing:1)
        printf '{"workflow_runs":[]}\n' ;;
      fallback:3)
        printf '{"workflow_runs":[{"head_sha":"cccccccccccccccccccccccccccccccccccccccc","conclusion":"success","status":"completed","created_at":"2026-11-01T00:00:00Z","html_url":"https://example.invalid/run/2"}]}\n' ;;
      fallback-red:3)
        printf '{"workflow_runs":[{"head_sha":"cccccccccccccccccccccccccccccccccccccccc","conclusion":"success","status":"completed","created_at":"2026-11-01T00:00:00Z","html_url":"https://example.invalid/run/2a"},{"head_sha":"dddddddddddddddddddddddddddddddddddddddd","conclusion":"failure","status":"completed","created_at":"2026-11-01T12:00:00Z","html_url":"https://example.invalid/run/2b"}]}\n' ;;
      nonpush:1)
        printf '{"workflow_runs":[{"head_sha":"%s","conclusion":"success","status":"completed","created_at":"2026-11-02T00:00:00Z","html_url":"https://example.invalid/run/1a"}]}\n' "${RELEASE_GATE_FAKE_ANCESTOR_SHA:-eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee}" ;;
      nonpush-red:1)
        printf '{"workflow_runs":[{"head_sha":"%s","conclusion":"failure","status":"completed","created_at":"2026-11-02T00:00:00Z","html_url":"https://example.invalid/run/1b"}]}\n' "${RELEASE_GATE_FAKE_ANCESTOR_SHA:-eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee}" ;;
      *) printf '{"workflow_runs":[{"head_sha":"%s","conclusion":"success","status":"completed","created_at":"2026-11-02T00:00:00Z","html_url":"https://example.invalid/run/%s"}]}\n' "${RELEASE_GATE_FAKE_MAIN_SHA:-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa}" "$id" ;;
    esac
    exit 0
    ;;
  *) echo "unexpected fake gh endpoint: $endpoint" >&2; exit 9 ;;
esac
FAKE_GH
  chmod +x "$tmp/bin/gh"
  git init -q "$tmp/gate-repo" || {
    echo "release-gate self-test: git init failed" >&2
    return 1
  }

  run_gate_case() {
    local fixture="$1" expected="$2" sha="${3:-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa}" got=0
    (
      cd "$tmp/gate-repo" &&
        GH_FIXTURE="$fixture" GH_TOKEN=test GH_REPO=owner/repo GITHUB_EVENT_NAME=push \
          PATH="$tmp/bin:$PATH" bash "$self_script" "$sha"
    ) >"$tmp/output" 2>&1 || got=$?
    if [ "$got" = "$expected" ]; then
      echo "ok: full gate fixture $fixture (exit $got)"
    else
      echo "NOT OK: full gate fixture $fixture (expected exit $expected, got $got)"
      cat "$tmp/output"
      failures=$((failures + 1))
    fi
  }
  run_gate_case success 0
  run_gate_case failed 1
  run_gate_case missing 1
  run_gate_case pending 1
  # Since 2026-11-16 no watched workflow is path-filtered (all are
  # nightly, judged by the non-push rule), so an older run that is not
  # the release SHA or its ancestor no longer passes: mcpx's fallback
  # run on an unrelated SHA now refuses the release.
  run_gate_case fallback 1
  run_gate_case fallback-red 1
  run_gate_case success 1 bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb

  # Malformed env/arguments fail closed with exit 2 before any API
  # call (#23932): padded token, path/query injection via GH_REPO
  # or MAIN_BRANCH, and non-hex/short release SHAs.
  run_gate_bad_env() {
    local desc="$1" sha="$2" got=0
    shift 2
    env GH_FIXTURE=success GH_TOKEN=test GH_REPO=owner/repo \
      GITHUB_EVENT_NAME=push PATH="$tmp/bin:$PATH" "$@" \
      bash "$0" "$sha" >"$tmp/output" 2>&1 || got=$?
    if [ "$got" = 2 ]; then
      echo "ok: malformed input rejected: $desc"
    else
      echo "NOT OK: malformed input [$desc] exit (expected 2, got $got)"
      cat "$tmp/output"
      failures=$((failures + 1))
    fi
  }
  HEX_SHA="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
  run_gate_bad_env "whitespace GH_TOKEN" "$HEX_SHA" GH_TOKEN='   '
  run_gate_bad_env "padded GH_TOKEN" "$HEX_SHA" GH_TOKEN=' test '
  run_gate_bad_env "GH_REPO path traversal" "$HEX_SHA" GH_REPO='owner/repo/../x'
  run_gate_bad_env "GH_REPO missing repo" "$HEX_SHA" GH_REPO='owner'
  run_gate_bad_env "GH_REPO query injection" "$HEX_SHA" GH_REPO='owner/repo?x=1'
  run_gate_bad_env "MAIN_BRANCH query injection" "$HEX_SHA" MAIN_BRANCH='main&per_page=1'
  run_gate_bad_env "MAIN_BRANCH with space" "$HEX_SHA" MAIN_BRANCH='main branch'
  run_gate_bad_env "MAIN_BRANCH traversal" "$HEX_SHA" MAIN_BRANCH='../main'
  run_gate_bad_env "non-hex release SHA" 'success-sha'
  run_gate_bad_env "short release SHA" 'abc123'

  # Ancestor logic against a real tiny git history: a run at the
  # release SHA or at a parent commit is at-or-before; a run at a
  # descendant, or a SHA that does not exist locally, is not.
  local gtmp parent_sha child_sha
  # Guard the mktemp result before use (#24127): an empty result
  # would build fixtures root-relative / judge garbage.
  gtmp="$(mktemp -d)" || gtmp=""
  if [ -z "$gtmp" ] || [ ! -d "$gtmp" ]; then
    echo "release-gate self-test: mktemp -d failed" >&2
    return 1
  fi
  git init -q "$gtmp"
  git -C "$gtmp" config user.email gate@example.invalid
  git -C "$gtmp" config user.name gate
  echo a >"$gtmp/a" && git -C "$gtmp" add a && git -C "$gtmp" commit -qm one
  parent_sha="$(git -C "$gtmp" rev-parse HEAD)"
  echo b >"$gtmp/b" && git -C "$gtmp" add b && git -C "$gtmp" commit -qm two
  child_sha="$(git -C "$gtmp" rev-parse HEAD)"
  in_repo_ancestor() { (cd "$gtmp" && is_ancestor_or_equal "$1" "$2"); }
  check "run at release SHA is at-or-before" 0 -- in_repo_ancestor "$child_sha" "$child_sha"
  check "run at parent commit is at-or-before" 0 -- in_repo_ancestor "$parent_sha" "$child_sha"
  check "run at child is NOT at-or-before parent" 1 -- in_repo_ancestor "$child_sha" "$parent_sha"
  check "unknown SHA is NOT at-or-before" 1 -- in_repo_ancestor "0000000000000000000000000000000000000000" "$child_sha"

  # Full gate, non-push workflow judged on an ancestor run: nix ci's
  # latest completed main run sits at the parent commit, everything
  # else is exact-SHA green at the child (the release SHA) — passes.
  # The same ancestor run red refuses; a descendant run (not yet in
  # the release) also refuses.
  run_gate_ancestor_case() {
    local fixture="$1" expected="$2" main_sha="$3" anc_sha="$4" release_sha="$5" got=0
    local script_path
    script_path="$(script_self_path)" || script_path=""
    if [ -z "$script_path" ]; then
      echo "NOT OK: cannot resolve script path for ancestor fixture $fixture"
      failures=$((failures + 1))
      return
    fi
    (cd "$gtmp" && GH_FIXTURE="$fixture" RELEASE_GATE_FAKE_MAIN_SHA="$main_sha" \
      RELEASE_GATE_FAKE_ANCESTOR_SHA="$anc_sha" GH_TOKEN=fake-token GH_REPO=owner/repo \
      GITHUB_EVENT_NAME=push PATH="$tmp/bin:$PATH" bash "$script_path" "$release_sha") \
      >"$tmp/output" 2>&1 || got=$?
    if [ "$got" = "$expected" ]; then
      echo "ok: full gate non-push fixture $fixture (exit $got)"
    else
      echo "NOT OK: full gate non-push fixture $fixture (expected exit $expected, got $got)"
      cat "$tmp/output"
      failures=$((failures + 1))
    fi
  }
  run_gate_ancestor_case nonpush 0 "$child_sha" "$parent_sha" "$child_sha"
  run_gate_ancestor_case nonpush-red 1 "$child_sha" "$parent_sha" "$child_sha"
  run_gate_ancestor_case nonpush 1 "$parent_sha" "$child_sha" "$parent_sha"

  # Leaked git redirection (#24248): a caller's GIT_DIR/GIT_WORK_TREE
  # pointing at a decoy repository that lacks these commits must not
  # change the verdict. Without the unset at the top, the ancestor proof
  # would look in the decoy, find no objects and refuse the green case.
  local decoy="$gtmp-decoy"
  git init -q "$decoy"
  leaked_gate_case() {
    GIT_DIR="$decoy/.git" GIT_WORK_TREE="$decoy" GIT_INDEX_FILE="$decoy/.git/index" \
      run_gate_ancestor_case "$@"
  }
  leaked_gate_case nonpush 0 "$child_sha" "$parent_sha" "$child_sha"
  leaked_gate_case nonpush-red 1 "$child_sha" "$parent_sha" "$child_sha"
  rm -rf "$gtmp" "$decoy"

  # Watched-list drift check (#20114): WATCHED_WORKFLOWS must match
  # main-broken.yml's workflow_run.workflows list exactly. Exercise
  # the comparison against synthetic files (matching passes, a
  # missing or extra watched workflow fails), then, when the real
  # main-broken.yml sits next to this script in a checkout, check
  # the real pair too.
  local drift_tmp
  # Guard the mktemp result before use (#24127): an empty result
  # would build fixtures root-relative / judge garbage.
  drift_tmp="$(mktemp -d)" || drift_tmp=""
  if [ -z "$drift_tmp" ] || [ ! -d "$drift_tmp" ]; then
    echo "release-gate self-test: mktemp -d failed" >&2
    return 1
  fi
  {
    echo "  workflow_run:"
    echo "    workflows:"
    for wf in "${WATCHED_WORKFLOWS[@]}"; do
      printf '      - "%s"\n' "$wf"
    done
    echo "    branches: [main]"
  } >"$drift_tmp/main-broken-matching.yml"
  {
    echo "  workflow_run:"
    echo "    workflows:"
    for wf in "${WATCHED_WORKFLOWS[@]}"; do
      if [ "$wf" != "pm-console nightly" ]; then
        printf '      - "%s"\n' "$wf"
      fi
    done
    echo "    branches: [main]"
  } >"$drift_tmp/main-broken-drifted.yml"
  check "watched list matches a matching main-broken.yml" 0 -- watched_lists_match "$drift_tmp/main-broken-matching.yml"
  check "watched list fails a drifted main-broken.yml (pm-console nightly missing)" 1 -- watched_lists_match "$drift_tmp/main-broken-drifted.yml"
  local script_dir self_path
  self_path="$(script_self_path)" || self_path=""
  script_dir=""
  [ -n "$self_path" ] && script_dir="$(dirname -- "$self_path")"
  if [ -n "$script_dir" ] && [ -f "$script_dir/../workflows/main-broken.yml" ]; then
    check "watched list matches the checkout's main-broken.yml" 0 -- watched_lists_match "$script_dir/../workflows/main-broken.yml"
  else
    echo "ok: main-broken.yml not present next to the script (live drift check skipped)"
  fi
  rm -rf "$drift_tmp"

  # Symlink anchor (#24081): a symlinked copy must judge the script's
  # own tree's main-broken.yml, not a decoy list beside the symlink.
  # The real fixture carries the matching list; the decoy carries a
  # drifted one, so judging the decoy fails the nested self-test.
  # RELEASE_GATE_ANCHOR_NESTED stops the nested run recursing here.
  if [ -z "${RELEASE_GATE_ANCHOR_NESTED:-}" ]; then
    local anchor_tmp anchor_status=0
    # Guard the mktemp result before use (#24127): an empty result
    # would build fixtures root-relative / judge garbage.
    anchor_tmp="$(mktemp -d)" || anchor_tmp=""
    if [ -z "$anchor_tmp" ] || [ ! -d "$anchor_tmp" ]; then
      echo "release-gate self-test: mktemp -d failed" >&2
      return 1
    fi
    mkdir -p "$anchor_tmp/real/.github/scripts" "$anchor_tmp/real/.github/workflows" \
      "$anchor_tmp/decoy/.github/scripts" "$anchor_tmp/decoy/.github/workflows"
    cp "$(script_self_path)" "$anchor_tmp/real/.github/scripts/release-gate.sh"
    {
      echo "  workflow_run:"
      echo "    workflows:"
      for wf in "${WATCHED_WORKFLOWS[@]}"; do
        printf '      - "%s"\n' "$wf"
      done
      echo "    branches: [main]"
    } >"$anchor_tmp/real/.github/workflows/main-broken.yml"
    sed '/pm-console nightly/d' "$anchor_tmp/real/.github/workflows/main-broken.yml" \
      >"$anchor_tmp/decoy/.github/workflows/main-broken.yml"
    ln -s "$anchor_tmp/real/.github/scripts/release-gate.sh" \
      "$anchor_tmp/decoy/.github/scripts/release-gate.sh"
    RELEASE_GATE_ANCHOR_NESTED=1 bash \
      "$anchor_tmp/decoy/.github/scripts/release-gate.sh" --self-test \
      >"$anchor_tmp/output" 2>&1 || anchor_status=$?
    if [ "$anchor_status" = 0 ]; then
      echo "ok: symlinked invocation judges the script tree, not the decoy tree"
    else
      echo "NOT OK: symlinked invocation self-test (exit $anchor_status)"
      cat "$anchor_tmp/output"
      failures=$((failures + 1))
    fi
    rm -rf "$anchor_tmp"
  fi

  # Unguarded-mktemp regression (#24127): stub mktemp to print
  # empty on the Nth call (N=1..4, one per guarded site above:
  # tmp/gtmp/drift_tmp/anchor_tmp); the nested self-test must
  # fail closed naming mktemp each time.
  # Skipped in the anchor-nested child: the outer run already
  # covers all four sites, and re-running four nested self-tests
  # there multiplies the suite's runtime for no new coverage.
  if [ -z "${RELEASE_GATE_MKTEMP_NESTED:-}" ] &&
    [ -z "${RELEASE_GATE_ANCHOR_NESTED:-}" ]; then
    local stub_dir="$tmp/mktemp-stub" allow nested_status
    mkdir -p "$stub_dir"
    cat >"$stub_dir/mktemp" <<'STUB'
#!/usr/bin/env bash
count=0
[ -f "$MKTEMP_COUNT_FILE" ] && count="$(cat "$MKTEMP_COUNT_FILE")"
count=$((count + 1))
printf '%s' "$count" >"$MKTEMP_COUNT_FILE"
if [ "$count" -gt "$MKTEMP_ALLOW" ]; then
  exit 0
fi
exec "$REAL_MKTEMP" "$@"
STUB
    chmod +x "$stub_dir/mktemp"
    for allow in 0 1 2 3; do
      nested_status=0
      # Clear ANCHOR_NESTED: when this block runs inside the
      # anchor-nested child, the anchor mktemp site is skipped
      # there, so the nested run must re-enable it to reach
      # site #4.
      RELEASE_GATE_MKTEMP_NESTED=1 RELEASE_GATE_ANCHOR_NESTED= \
        MKTEMP_ALLOW="$allow" \
        MKTEMP_COUNT_FILE="$tmp/mktemp-count" \
        REAL_MKTEMP="$(command -v mktemp)" \
        PATH="$stub_dir:$PATH" \
        bash "$0" --self-test >"$tmp/mktemp-out" 2>&1 || nested_status=$?
      rm -f "$tmp/mktemp-count"
      if [ "$nested_status" != 0 ] &&
        grep -q 'mktemp -d failed' "$tmp/mktemp-out"; then
        echo "ok: empty mktemp result #$((allow + 1)) fails closed naming mktemp"
      else
        echo "NOT OK: empty mktemp result #$((allow + 1)) (exit $nested_status)"
        cat "$tmp/mktemp-out"
        failures=$((failures + 1))
      fi
    done
  fi

  # Argument handling (no network): unknown flags fail fast, and the
  # whole command line is accounted for (#23753).
  local arg_status=0
  bash "$0" --bogus >/dev/null 2>&1 || arg_status=$?
  if [ "$arg_status" = 2 ]; then
    echo "ok: --bogus flag rejected"
  else
    echo "NOT OK: --bogus flag exit (expected 2, got $arg_status)"
    failures=$((failures + 1))
  fi
  local bad_args
  for bad_args in '""' '--audit --audit' '--self-test --bogus' 'abc123 --self-test' '--audit ""'; do
    arg_status=0
    # shellcheck disable=SC2086 # deliberate word-splitting of the arg list
    eval "bash \"$0\" $bad_args" >/dev/null 2>&1 || arg_status=$?
    if [ "$arg_status" = 2 ]; then
      echo "ok: malformed command line rejected: $bad_args"
    else
      echo "NOT OK: malformed command line [$bad_args] exit (expected 2, got $arg_status)"
      failures=$((failures + 1))
    fi
  done
  if [ "$failures" = 0 ]; then
    echo "release-gate self-test: all pass"
    return 0
  fi
  echo "release-gate self-test: $failures failure(s)" >&2
  return 1
}

AUDIT=0
SHA=""

# --self-test/--help are sole-argument modes (#23753): combined with
# anything else they must not silently ignore the other arguments.
if [ $# -eq 1 ]; then
  case "$1" in
  --self-test)
    self_test
    exit $?
    ;;
  --help | -h)
    sed -n '2,30p' "$0"
    exit 0
    ;;
  esac
fi

while [ $# -gt 0 ]; do
  case "$1" in
  --audit)
    [ "$AUDIT" -eq 0 ] || die "duplicate --audit"
    AUDIT=1
    shift
    ;;
  --self-test | --help | -h)
    die "$1 must be the only argument"
    ;;
  -*) die "unknown flag $1" ;;
  "")
    die "empty SHA argument (omit it to default to GITHUB_SHA/HEAD)"
    ;;
  *)
    [ -z "$SHA" ] || die "only one SHA argument is accepted"
    SHA="$1"
    shift
    ;;
  esac
done

if ! check_watched_workflow_sync; then
  die "WATCHED_WORKFLOWS does not match .github/workflows/main-broken.yml workflow_run.workflows"
fi

GH_REPO="${GH_REPO:-${GITHUB_REPOSITORY:-}}"
[ -n "$GH_REPO" ] || die "GH_REPO (or GITHUB_REPOSITORY) is required"
command -v gh >/dev/null 2>&1 || die "the gh CLI is required"
command -v jq >/dev/null 2>&1 || die "the jq CLI is required"
[ -n "${GH_TOKEN:-}" ] || die 'GH_TOKEN is required (in CI: ${{ github.token }})'

# Fail closed on malformed env/arguments before any API call
# (#23932): GH_REPO and MAIN_BRANCH are interpolated into the API
# URL path and query string, so whitespace, "..", "?", "#", or "&"
# in them would redirect the gate or inject query parameters; a
# padded/whitespace GH_TOKEN is not a credential; and a non-hex
# release SHA is not a commit this gate can judge. Never echo the
# token value.
if [[ ! $GH_TOKEN =~ ^[!-~]+$ ]]; then
  die "GH_TOKEN is malformed (contains whitespace/control characters)"
fi
if [[ ! $GH_REPO =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] ||
  [[ $GH_REPO == .* ]] || [[ $GH_REPO == */.* ]] ||
  [[ $GH_REPO == *..* ]]; then
  die "GH_REPO must be exactly owner/repo with safe name characters, got: $GH_REPO"
fi
if [[ ! $MAIN_BRANCH =~ ^[A-Za-z0-9][A-Za-z0-9._/-]*$ ]] ||
  [[ $MAIN_BRANCH == *..* ]] || [[ $MAIN_BRANCH == *//* ]] ||
  [[ $MAIN_BRANCH == */ ]] || [[ $MAIN_BRANCH == *. ]]; then
  die "MAIN_BRANCH is not a safe branch name, got: $MAIN_BRANCH"
fi

if [ -z "$SHA" ]; then
  if [ -n "${GITHUB_SHA:-}" ]; then
    SHA="$GITHUB_SHA"
  else
    SHA="$(git rev-parse HEAD 2>/dev/null)" || die "no SHA given and HEAD is unreadable"
  fi
fi

if [[ ! $SHA =~ ^[0-9a-fA-F]{40}$ && ! $SHA =~ ^[0-9a-fA-F]{64}$ ]]; then
  die "release SHA must be a 40- or 64-character hex commit SHA, got: $SHA"
fi
SHA="$(printf '%s' "$SHA" | tr 'A-F' 'a-f')"

refuse() {
  verdict_fail "$*"
  echo 'release-gate: override path: see .github/ci-policy.md "Release gate" —'
  echo "release-gate: fix forward on main, wait for green, re-tag the new head."
  if [ "$AUDIT" = 1 ]; then
    echo "release-gate: audit mode: not blocking (exit 0)."
    exit 0
  fi
  exit 1
}

echo "release-gate: checking $SHA in $GH_REPO (main-gate: ${#WATCHED_WORKFLOWS[@]} watched workflows)"

main_head="$(gh api "repos/$GH_REPO/branches/$MAIN_BRANCH" | jq -r '.commit.sha')" ||
  die "could not read the current $MAIN_BRANCH head"
if [[ ! $main_head =~ ^[0-9a-fA-F]{40}$ && ! $main_head =~ ^[0-9a-fA-F]{64}$ ]]; then
  die "could not read a hex $MAIN_BRANCH head from the API (got: $main_head)"
fi
echo "release-gate: $MAIN_BRANCH head is $main_head"

if ! verdict_for_event "${GITHUB_EVENT_NAME:-push}" "$SHA" "$main_head"; then
  refuse "release SHA $SHA is not the current $MAIN_BRANCH head ($main_head). Tag the current head after it goes green."
fi

failures=0
workflows_pages_json="$(gh api --paginate --slurp "repos/$GH_REPO/actions/workflows?per_page=100")" ||
  die "could not list repository workflows"
workflows_json="$(jq -c '[.[] | .workflows[]]' <<<"$workflows_pages_json")" ||
  die "could not decode repository workflow pages"
for wf in "${WATCHED_WORKFLOWS[@]}"; do
  wid="$(jq -r --arg name "$wf" '.[] | select(.name == $name) | .id' <<<"$workflows_json" | head -n 1)"
  if [ -z "${wid:-}" ]; then
    verdict_fail "$wf: no workflow with that name (renamed? update release-gate.sh AND main-broken.yml together)"
    failures=$((failures + 1))
    continue
  fi
  if is_non_push "$wf"; then
    # No push trigger: judge the latest completed run on main (any
    # event) whose head SHA is the release SHA or an ancestor of it.
    runs_json="$(gh api "repos/$GH_REPO/actions/workflows/$wid/runs?branch=$MAIN_BRANCH&per_page=100")" ||
      die "could not list runs for $wf"
    run_json=""
    while IFS= read -r cand; do
      [ -n "$cand" ] || continue
      cand_sha="$(jq -r '.head_sha // empty' <<<"$cand")"
      if [ -n "$cand_sha" ] && is_ancestor_or_equal "$cand_sha" "$SHA"; then
        run_json="$cand"
        break
      fi
    done < <(jq -c '[.workflow_runs[] | select(.status == "completed")] | sort_by(.created_at) | reverse | .[]' <<<"$runs_json")
    basis="latest completed main run at-or-before the release SHA (non-push workflow)"
    if [ -z "$run_json" ]; then
      verdict_fail "$wf: no completed run on $MAIN_BRANCH at or before $SHA (missing main-gate signal)"
      failures=$((failures + 1))
      continue
    fi
    conclusion="$(jq -r '.conclusion // empty' <<<"$run_json")"
    status="$(jq -r '.status // empty' <<<"$run_json")"
    url="$(jq -r '.html_url // empty' <<<"$run_json")"
    run_sha="$(jq -r '.head_sha // empty' <<<"$run_json")"
    if verdict_for_conclusion "$conclusion" "$status"; then
      echo "release-gate: green ($basis): $wf ($url)"
    else
      verdict_fail "$wf: conclusion=${conclusion:-none} status=${status:-none} run-sha=${run_sha:-none} [$basis] ($url)"
      failures=$((failures + 1))
    fi
    continue
  fi
  runs_json="$(gh api "repos/$GH_REPO/actions/workflows/$wid/runs?branch=$MAIN_BRANCH&event=push&per_page=100")" ||
    die "could not list runs for $wf"
  run_json="$(jq -c --arg sha "$SHA" '[.workflow_runs[] | select(.head_sha == $sha)] | sort_by(.created_at) | last // empty' <<<"$runs_json")"
  basis="exact-SHA run"
  if [ -z "$run_json" ]; then
    if ! is_path_filtered "$wf"; then
      # Not path-filtered: this workflow runs on every push to main (or is
      # expected to), so a missing exact-SHA run means its verdict on the
      # tagged code does not exist yet — refuse rather than judge an
      # older run.
      verdict_fail "$wf: no push run on $SHA (exact-SHA run required; workflow is not path-filtered)"
      failures=$((failures + 1))
      continue
    fi
    # No push run on this SHA: normal for a path-filtered workflow when the
    # release commit is outside its paths. Fall back to that workflow's
    # latest push-to-main run — its current verdict on main. The SHA is
    # already pinned to the main head above, so this judges main health.
    run_json="$(jq -c '[.workflow_runs[]] | sort_by(.created_at) | last // empty' <<<"$runs_json")"
    basis="latest-main fallback (no push run on $SHA)"
  fi
  if [ -z "$run_json" ]; then
    verdict_fail "$wf: no push-to-main runs at all (missing main-gate signal)"
    failures=$((failures + 1))
    continue
  fi
  conclusion="$(jq -r '.conclusion // empty' <<<"$run_json")"
  status="$(jq -r '.status // empty' <<<"$run_json")"
  url="$(jq -r '.html_url // empty' <<<"$run_json")"
  run_sha="$(jq -r '.head_sha // empty' <<<"$run_json")"
  if verdict_for_conclusion "$conclusion" "$status"; then
    echo "release-gate: green ($basis): $wf ($url)"
  else
    verdict_fail "$wf: conclusion=${conclusion:-none} status=${status:-none} run-sha=${run_sha:-none} [$basis] ($url)"
    failures=$((failures + 1))
  fi
done

if [ "$failures" != 0 ]; then
  refuse "$failures main-gate workflow(s) not green for $SHA."
fi

verdict_pass "$SHA is the current $MAIN_BRANCH head with all ${#WATCHED_WORKFLOWS[@]} main-gate workflows green."
