#!/usr/bin/env bash
# project-reconcile.sh — Stage-4 reconciliation for the org GitHub Project
# "Developing Today" (developing-today #4, PVT_kwDOAZNvF84Bouay).
# Design + spec: developing-today/code#910 (prep comment 6404216307, creation run 2026-10-25).
#
# SINGLE-WRITER RULE: only the orchestrator runs this script with --apply
# (hourly, from the orchestration-pass job). Agents never write the Project
# directly; they work issues/branches/PRs and this pass syncs Status from
# those observable signals.
#
# Usage:
#   project-reconcile.sh [--dry-run] [--full]   # print proposals + discovery
#   project-reconcile.sh --apply [--full]       # apply ALL computed updates (no cap)
#
# Status mapping (from issue/PR signals, per #910):
#   issue CLOSED                                -> Done
#   open non-draft PR referencing the issue     -> In Review
#   open draft PR referencing the issue, or a   -> In Progress
#     branch named for the issue
#   otherwise                                   -> Todo
# "Referencing" = the issue's timeline cross-references the PR, the PR lists
# the issue in closing-issues references, the PR title/body mentions #N, or
# the PR's head branch names the issue.
# --apply order: closed->Done first, then In Review, In Progress, Todo.
#
# DATE-PROPOSE contract (code#1219, decision comment 7111607521): for a fixed
# proposal date, Today proposes Start=Target=that date; Week proposes Target
# +7 days; Month +30 days; Quarter +90 days. A proposal is report-only in this
# slice. If either date already exists, both are protected. Done items are
# skipped. Missing Horizon values are also reported as HORIZON-PROPOSE from
# the same pass's classified Status: In Review -> Today, In Progress -> Week,
# Todo -> Month. Quarter remains explicit because the existing signals do not
# identify long-range intent. Missing Area values with a native parent are
# reported as AREA-PROPOSE only when that parent Project item has an explicit
# Area. These reports are read-only; the orchestrator remains the only writer.
# PROJECT_RECONCILE_PROPOSAL_DATE may pin the UTC proposal date for a repeatable
# report; otherwise the UTC date at invocation is used.
#
# Performance (2026-10-28, code#1408 — the per-item REST scan used to take
# 10+ minutes and intermittently blew the pass's 600s step timeout):
#   * BATCHED: issue state/updatedAt and timeline cross-references for all
#     Project items are fetched with a few GraphQL queries per repo
#     (aliased issue fields), not one `gh issue view` + timeline call per
#     item. Per-repo open-PR and branch signals were already batched.
#     If a repo's batched query fails, that repo falls back to the legacy
#     per-item REST path, so a GraphQL outage degrades to slow, not wrong.
#   * INCREMENTAL: project-reconcile-state.json (beside this script) stores
#     each item's last proposal plus the signal snapshot it came from
#     (issue state + updatedAt, and a hash of the repo's open-PR/branch
#     signals). An item whose snapshot is unchanged reuses its stored
#     proposal and skips the timeline fetch entirely. Cross-reference
#     events bump the issue's updatedAt, and any open-PR or branch change
#     flips the repo signal hash, so a stale reuse cannot survive a signal
#     change. Missing/corrupt state, or --full, forces a full recompute.
#
# Auto-add (stage-3 rule, #910 prep comment): open issues labeled
# now/next/epic in the four fleet repos that are not Project items yet are
# ADDED in --apply mode (Status=Todo; Kind=Epic when the epic label is
# present, else Task), in the same pass as the status writes (no writes cap since 2026-11-12).
# (Was report-only until 2026-11-05 — the candidates were noted every pass
# and never landed; the pass body has specified the adds all along.)
#
# Rate-limit ladder (2026-11-05, code#6129; rebuilt 2026-11-12, code#8887):
# Project calls run through `fleet gh`, whose token rotation (personal,
# then the fleet App's installation tokens — each a separate rate bucket)
# fails over inside the call on rate-limit and permission refusals. The
# old script-local ladder (Projects-only PAT -> probe-gated paperwork App
# retry) is retired. What survives: when a write STILL surfaces a rate
# limit after the whole rotation, the remaining computed writes queue
# into the fleet action outbox (kind project-sync) for the
# action-outbox-processor to drain via project-sync-apply.sh. Queued
# writes are idempotent set-to-value ops guarded by current state at
# drain time, so a later live pass and a draining outbox cannot conflict
# destructively.
# RECONCILE_FORCE_LIMIT=1 simulates a rate limit on the first live write
# (test hook proving the queue leg on demand; cf. gh-post's skip hooks).
#
# Credentials: Project reads/writes go through `fleet gh` (code#8887),
# which resolves its rotation tokens by name from the fleet secrets
# broker at runtime — this script fetches no token of its own anymore.
# Issue/PR/branch/label signals use the normal sandbox gh auth.
#
# Repairs (2026-11-08, code#1408 — Drew: "fix it don't just notice it's
# broken"; the reconcile wrote nothing for days):
#   * DEFAULT MODE IS NOW --apply. A bare invocation used to default to
#     --dry-run, and the hourly orchestration pass invokes this script
#     with NO mode flag (its body says only "run it"), so every pass
#     computed ~280 proposals and wrote nothing. --dry-run stays an
#     explicit opt-in. (Each pass's own log now records mode= on line 1.)
#   * Token fetch goes through `fleet secrets get github.project-token`
#     (the broker route the pass body specifies) instead of a raw
#     Bitwarden CLI lookup, which intermittently returned nothing under
#     pass load and killed runs at the field-list step with a misleading
#     "(token scopes?)" error. The real gh stderr is now logged on
#     field-list/item-list failure instead of the bare guess.
#   * STATE BUG: the incremental state file was only rewritten at the end
#     of the proposal phase, which the 1500s timeout kept killing — and
#     state entries carry issue updatedAt values, so recompute anyway.
#     The timeout itself came from the legacy per-item REST fallback
#     (2 REST calls × ~500 items) whenever a batched GraphQL query hit
#     the shared user-token rate limit. The fallback now engages ONLY
#     when the batched query failed for a non-rate-limit reason AND the
#     repo has at most FALLBACK_MAX items; otherwise the repo's stored
#     proposals are reused for this pass (state-preserving, no mass REST
#     storm) and the pass still completes and persists fresh state.
#   * IDENTITY REWIRE (2026-11-12, code#8887): Project calls now run
#     through `fleet gh` instead of the script fetching the Projects-only
#     `github.project-token` PAT. That PAT's missing repository scopes
#     were the direct cause of this tracker's originating failure
#     (milestone writes refused with "Resource not accessible by
#     personal access token", 49 updates stranded, code#1408); the
#     rotation's identities all carry the repository + Projects scopes
#     the pass needs, and a refusal under one fails over to the next.
#
# Writer-of-record lease guard (2026-12-03, code#19441, parent #12831):
# at startup the script reads the board's writer-of-record lease (the
# `currentWriterLease` primitive from PR #18880, in
# pm-stack/pm-service/src/tenant-store/d1.ts; flip procedure in
# pm-stack/pm-service/WRITER-LEASE-FLIP-RUNBOOK.md). When the lease
# names the hosted writer, the script starts in read-only verifier
# mode: it computes and reports drift exactly as a dry run does, but
# performs no Project writes — even when invoked with --apply. When the
# lease names the laptop incumbent, or no lease has ever been acquired
# for the board, behavior is unchanged. The lease read fails closed:
# a configured lease source that is unreadable or malformed leaves the
# script in verifier mode, never in apply mode. Lease source:
# $PROJECT_RECONCILE_WRITER_LEASE_FILE when set, else writer-lease.json
# beside this script when present — a JSON file holding the lease
# object exactly as currentWriterLease returns it
# ({"boardId":"devtoday-main","writer":"hosted","epoch":2,
# "heartbeatAt":"..."}), exported by the flip operator. The mode taken
# and the lease value read are printed in the run's header output.
# Fixture tests: project-reconcile.test.sh beside this script.
set -uo pipefail

ORG="developing-today"
PROJECT_NUMBER=4
PROJECT_ID="PVT_kwDOAZNvF84Bouay"
# MAX_UPDATES REMOVED (2026-11-12, Drew: "raise the limits I never
# wanted a 25 limit. scan them all, or paginate"): the writes-per-pass
# cap (25 when introduced by the 2026-11-08 repair, later 250) was a
# pacing control from that fix, never Drew's ask. A pass now applies
# ALL its computed proposals and auto-adds. WRITES_USED survives as a
# counter only. The rate-limit outbox ladder below remains the safety
# valve if every rotation bucket is spent mid-pass.
# Item scan (fixed 2026-11-12, code#1408 - Drew: "fix it"): the board is
# read by explicit GraphQL cursor pagination until the item list is
# exhausted, so EVERY item is scanned whatever the count. The old
# ITEM_LIMIT=1000 was a --limit handed to `gh project item-list`, set on
# 2026-11-05 when the project held 200 items as stay-above headroom a
# human had to keep ahead of the count; item-list truncates silently at
# the limit, so once the project grew past 1,000 (1,229 on 2026-11-12)
# ~229 items were invisible to both the status sync and the auto-add
# presence check (double-add risk). ITEM_LIMIT survives only as an
# emergency brake: set it >0 to stop the scan after that many items.
# The default 0 means "everything".
ITEM_LIMIT="${ITEM_LIMIT:-0}"
# Discovery scope = the four fleet repos (matches the #910 backfill scope).
DISCOVERY_REPOS=("developing-today/code" "developing-today-forks/opencode" "developing-today-forks/openchamber" "dezren39/darwin-nix")
GATE_LABELS=("now" "next" "epic")
STATE_FILE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/project-reconcile-state.json"

MODE="apply"
MODE_SEEN=0
FULL=0
FULL_SEEN=0
for arg in "$@"; do
  case "$arg" in
  --dry-run | --apply)
    if [[ $MODE_SEEN == 1 ]]; then
      echo "usage: $0 [--dry-run|--apply] [--full] (choose one mode flag)" >&2
      exit 2
    fi
    MODE_SEEN=1
    [[ $arg == --dry-run ]] && MODE="dry-run" || MODE="apply"
    ;;
  --full)
    if [[ $FULL_SEEN == 1 ]]; then
      echo "usage: $0 [--dry-run|--apply] [--full] (--full may appear once)" >&2
      exit 2
    fi
    FULL=1
    FULL_SEEN=1
    ;;
  *)
    echo "usage: $0 [--dry-run|--apply] [--full]" >&2
    exit 2
    ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=project4-date-proposals.sh
source "$SCRIPT_DIR/project4-date-proposals.sh"
# shellcheck source=project4-area-proposals.sh
source "$SCRIPT_DIR/project4-area-proposals.sh"
PROPOSAL_DATE="${PROJECT_RECONCILE_PROPOSAL_DATE:-$(date -u +%F)}"
if ! project4_valid_proposal_date "$PROPOSAL_DATE"; then
  echo "usage: PROJECT_RECONCILE_PROPOSAL_DATE must be a real YYYY-MM-DD date" >&2
  exit 2
fi

log() { printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*"; }

# ------------------------------------------- writer-of-record lease guard
# (code#19441; see the header note. Runs before any Project call: when it
# engages verifier mode it rewrites MODE to dry-run, and every write path
# in this script is gated on MODE=apply, so a guarded run computes and
# reports drift but performs zero Project writes.)
BOARD_ID="devtoday-main"
LEASE_SOURCE_EXPECTED=0
if [[ -n ${PROJECT_RECONCILE_WRITER_LEASE_FILE:-} ]]; then
  WRITER_LEASE_FILE="$PROJECT_RECONCILE_WRITER_LEASE_FILE"
  LEASE_SOURCE_EXPECTED=1
else
  WRITER_LEASE_FILE="$SCRIPT_DIR/writer-lease.json"
  [[ -e $WRITER_LEASE_FILE ]] && LEASE_SOURCE_EXPECTED=1
fi
GUARD_MODE="apply"
LEASE_DESC="none (no lease source present; no lease has been acquired for this board)"
if [[ $LEASE_SOURCE_EXPECTED == 1 ]]; then
  _lease_json="$(cat "$WRITER_LEASE_FILE" 2>/dev/null || true)"
  _lease_board="$(jq -r '.boardId // empty' <<<"$_lease_json" 2>/dev/null || true)"
  _lease_writer="$(jq -r '.writer // empty' <<<"$_lease_json" 2>/dev/null || true)"
  _lease_epoch="$(jq -r '.epoch // empty' <<<"$_lease_json" 2>/dev/null || true)"
  if [[ $_lease_board == "$BOARD_ID" && $_lease_writer == "hosted" &&
    $_lease_epoch =~ ^[0-9]+$ && $_lease_epoch -ge 1 ]]; then
    GUARD_MODE="verifier"
    LEASE_DESC="writer=hosted epoch=$_lease_epoch board=$BOARD_ID (source: $WRITER_LEASE_FILE)"
  elif [[ $_lease_board == "$BOARD_ID" && $_lease_writer == "laptop" &&
    $_lease_epoch =~ ^[0-9]+$ && $_lease_epoch -ge 1 ]]; then
    LEASE_DESC="writer=laptop epoch=$_lease_epoch board=$BOARD_ID (source: $WRITER_LEASE_FILE)"
  else
    # Unreadable or malformed lease (bad JSON, wrong board, unknown
    # writer, missing/invalid epoch): fail closed to verifier mode.
    GUARD_MODE="verifier"
    LEASE_DESC="UNREADABLE/MALFORMED lease at $WRITER_LEASE_FILE — failing closed to verifier mode"
  fi
fi
if [[ $GUARD_MODE == "verifier" ]]; then
  MODE="dry-run"
fi
log "writer-lease guard: guard=$GUARD_MODE lease=[$LEASE_DESC] effective mode=$MODE"

# ---------------------------------------------------------------- credentials
# Project calls run through `fleet gh` (code#8887): the fleet binary's
# gh passthrough, which resolves the rotation itself — personal token
# first, then the fleet App's installation tokens — and fails over on
# rate-limit and permission refusals. This script fetches no token of
# its own (the Projects-only PAT fetch and the paperwork probe ladder
# are retired). Signal reads keep the normal gh auth.
ghp() { fleet gh "$@"; }           # project calls: fleet gh rotation
ghn() { env -u GH_TOKEN gh "$@"; } # normal sandbox gh auth

is_limit() { grep -qi "rate limit" <<<"$1"; }

TMPD="$(mktemp -d)"
trap 'rm -rf "$TMPD"' EXIT

# ------------------------------------------------------ outbox queue plumbing
QUEUE_JSON="$TMPD/queue-writes.json"
echo '[]' >"$QUEUE_JSON"
QUEUED=0
queue_write() { # $1 = one write object as JSON text
  jq --argjson w "$1" '. + [$w]' "$QUEUE_JSON" >"$QUEUE_JSON.tmp" && mv "$QUEUE_JSON.tmp" "$QUEUE_JSON"
  QUEUED=$((QUEUED + 1))
}
flush_queue() { # append one project-sync entry to the action outbox
  [[ $QUEUED -gt 0 ]] || return 0
  local dir stamp sync_file ob_id now entry idx today n m
  dir="$(dirname "$STATE_FILE")"
  stamp="$(date -u +%Y%m%d-%H%M%S)"
  sync_file="project-sync-$stamp.json"
  today="$(date -u +%Y-%m-%d)"
  jq -n --arg org "$ORG" --argjson num "$PROJECT_NUMBER" --arg pid "$PROJECT_ID" \
    --arg ts "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --slurpfile w "$QUEUE_JSON" \
    '{version:1, org:$org, project:$num, project_id:$pid, computed_at:$ts, writes:$w[0]}' \
    >"$dir/$sync_file"
  n=0
  while read -r m; do [[ ${m:-0} -gt $n ]] && n="$m"; done \
    < <(grep -oE "### OB-$today-[0-9]+" "$dir/action-outbox.md" 2>/dev/null | grep -oE '[0-9]+$' || true)
  printf -v ob_id "OB-%s-%03d" "$today" "$((n + 1))"
  now="$(date -u +"%Y-%m-%d %H:%M UTC")"
  entry="### $ob_id · project-sync · $ORG/project-$PROJECT_NUMBER
- status: prepared
- prepared_by: project-reconcile.sh $now
- computed_at: $(date -u +%Y-%m-%dT%H:%M:%SZ)
- writes_file: hidden_files/$sync_file
- writes: $QUEUED idempotent Project write(s) (status syncs + label-gated adds) computed this pass; state guards in project-sync-apply.sh make re-execution safe
- attempts: 0
- last_error: -
- note: enqueued by project-reconcile.sh after the GitHub rate limit killed the live apply phase (code#910 Stage 4 / code#6129 ladder)
"
  idx="$(grep -n "^## Done" "$dir/action-outbox.md" | head -1 | cut -d: -f1)"
  if [[ -n $idx ]]; then
    {
      head -n $((idx - 1)) "$dir/action-outbox.md"
      printf '%s\n' "$entry"
      tail -n +"$idx" "$dir/action-outbox.md"
    } \
      >"$dir/action-outbox.md.tmp" && mv "$dir/action-outbox.md.tmp" "$dir/action-outbox.md"
  else
    printf '\n%s\n' "$entry" >>"$dir/action-outbox.md"
  fi
  log "QUEUED $ob_id — $QUEUED Project write(s) enqueued in the action outbox (writes_file: hidden_files/$sync_file)"
}

# ------------------------------------------------- resolve Status field by name
# (field/option IDs are brittle across project edits — #910 intake note)
FIELDS_JSON="$(ghp project field-list "$PROJECT_NUMBER" --owner "$ORG" --format json 2>"$TMPD/fields.err")" || {
  # fleet gh has already rotated through every identity inside that
  # call; a failure here is real — surface gh's own stderr and stop
  # (the compute phase has nothing to queue).
  echo "ERROR: gh project field-list failed: $(head -c 300 "$TMPD/fields.err")" >&2
  exit 1
}
STATUS_FIELD_ID="$(jq -r '.fields[] | select(.name=="Status") | .id' <<<"$FIELDS_JSON")"
[[ -n $STATUS_FIELD_ID && $STATUS_FIELD_ID != "null" ]] || {
  echo "ERROR: Status field not found" >&2
  exit 1
}
declare -A OPTION_ID=()
for opt in "Todo" "In Progress" "In Review" "Done"; do
  OPTION_ID["$opt"]="$(jq -r --arg n "$opt" '.fields[] | select(.name=="Status") | .options[]? | select(.name==$n) | .id' <<<"$FIELDS_JSON")"
  [[ -n ${OPTION_ID[$opt]} ]] || {
    echo "ERROR: Status option '$opt' not found" >&2
    exit 1
  }
done
# Date fields are soft for the existing Status pass, but date application
# fails closed if either field is absent: never guess an ID or write elsewhere.
START_DATE_FIELD_ID="$(jq -r '.fields[] | select(.name=="Start date") | .id // empty' <<<"$FIELDS_JSON")"
TARGET_DATE_FIELD_ID="$(jq -r '.fields[] | select(.name=="Target date") | .id // empty' <<<"$FIELDS_JSON")"
DATE_FIELDS_AVAILABLE=1
if [[ -z $START_DATE_FIELD_ID || -z $TARGET_DATE_FIELD_ID ]]; then
  DATE_FIELDS_AVAILABLE=0
  log "WARNING: Start date or Target date field missing; DATE-APPLY will be skipped"
fi
# Kind field (for auto-adds) — soft: adds proceed without Kind if it vanishes.
KIND_FIELD_ID="$(jq -r '.fields[] | select(.name=="Kind") | .id // empty' <<<"$FIELDS_JSON")"
declare -A KIND_OPTION_ID=()
if [[ -n $KIND_FIELD_ID ]]; then
  for opt in "Task" "Epic"; do
    KIND_OPTION_ID["$opt"]="$(jq -r --arg n "$opt" '.fields[] | select(.name=="Kind") | .options[]? | select(.name==$n) | .id' <<<"$FIELDS_JSON")"
  done
else
  log "WARNING: Kind field not found — auto-adds will skip the Kind set"
fi

# ---------------------------------------------------------------- project items
# Cursor-paginated GraphQL scan of ALL project items (see the ITEM_LIMIT
# note above). Each page is reshaped into the `gh project item-list
# --format json` shape the rest of the script consumes:
# {items: [{id, status?, content: {repository, number}}]}. Draft items
# carry empty content (the proposal phase skips them, as before), and a
# node carries "status" only when its Status field is set.
ITEMS_PAGES="$TMPD/items-pages.jsonl"
: >"$ITEMS_PAGES"
_cursor=""
_pages=0
_total=""
while :; do
  _args=(-f query='query($owner:String!,$num:Int!,$after:String){organization(login:$owner){projectV2(number:$num){items(first:100,after:$after){totalCount pageInfo{hasNextPage endCursor} nodes{id statusValue:fieldValueByName(name:"Status"){... on ProjectV2ItemFieldSingleSelectValue{name}} horizonValue:fieldValueByName(name:"Horizon"){... on ProjectV2ItemFieldSingleSelectValue{name}} areaValue:fieldValueByName(name:"Area"){... on ProjectV2ItemFieldSingleSelectValue{name}} startValue:fieldValueByName(name:"Start date"){... on ProjectV2ItemFieldDateValue{date}} targetValue:fieldValueByName(name:"Target date"){... on ProjectV2ItemFieldDateValue{date}} content{... on Issue{number repository{nameWithOwner} parent{number repository{nameWithOwner}}} ... on PullRequest{number repository{nameWithOwner}}}}}}}}' -f owner="$ORG" -F num="$PROJECT_NUMBER")
  [[ -n $_cursor ]] && _args+=(-f after="$_cursor")
  _page="$(ghp api graphql "${_args[@]}" 2>"$TMPD/items.err")" || {
    echo "ERROR: project items page fetch failed: $(head -c 300 "$TMPD/items.err")" >&2
    exit 1
  }
  jq -e '.data.organization.projectV2.items' <<<"$_page" >/dev/null 2>&1 || {
    echo "ERROR: project items page malformed: $(head -c 300 <<<"$_page")" >&2
    exit 1
  }
  jq -c '.data.organization.projectV2.items.nodes[]
         | {id: .id}
           + (if .statusValue.name then {status: .statusValue.name} else {} end)
           + (if .horizonValue.name then {horizon: .horizonValue.name} else {} end)
            + (if .areaValue.name then {area: .areaValue.name} else {} end)
           + (if .startValue.date then {start_date: .startValue.date} else {} end)
           + (if .targetValue.date then {target_date: .targetValue.date} else {} end)
           + {content: (if .content.number then
               {repository: .content.repository.nameWithOwner, number: .content.number}
               + (if .content.parent.number then {parent: {repository: .content.parent.repository.nameWithOwner, number: .content.parent.number}} else {} end)
             else {} end)}' \
    <<<"$_page" >>"$ITEMS_PAGES"
  _pages=$((_pages + 1))
  _total="$(jq -r '.data.organization.projectV2.items.totalCount' <<<"$_page")"
  _next="$(jq -r '.data.organization.projectV2.items.pageInfo.hasNextPage' <<<"$_page")"
  _sofar="$(grep -c . "$ITEMS_PAGES" || true)"
  if [[ $ITEM_LIMIT -gt 0 && $_sofar -ge $ITEM_LIMIT ]]; then
    log "WARNING: ITEM_LIMIT=$ITEM_LIMIT emergency brake hit - scan stopped at $_sofar item(s); board NOT fully scanned"
    break
  fi
  [[ $_next == "true" ]] || break
  _cursor="$(jq -r '.data.organization.projectV2.items.pageInfo.endCursor' <<<"$_page")"
done
ITEMS_JSON="$(jq -s '{items: .}' "$ITEMS_PAGES")"
ITEM_COUNT="$(jq '.items | length' <<<"$ITEMS_JSON")"
log "item scan: $_pages page(s) paginated, $ITEM_COUNT item(s) collected (project totalCount=$_total)"
AREA_PROPOSAL_JSON="$(project4_area_proposals_json "$ITEMS_JSON")"
project4_area_proposal_report "$AREA_PROPOSAL_JSON"
if [[ $ITEM_LIMIT -eq 0 && -n $_total && $ITEM_COUNT != "$_total" ]]; then
  log "WARNING: collected $ITEM_COUNT item(s) but project totalCount is $_total (board changed mid-scan?) - continuing with what was collected"
fi
log "project #$PROJECT_NUMBER '$ORG' — $ITEM_COUNT items; mode=$MODE; cap=none; full=$FULL"

# ------------------------------------------------------- incremental state load
# STORED_* keyed by "<repo>#<num>"; reuse requires issue state + updatedAt
# and the repo signal hash all unchanged (see header).
declare -A STORED_STATE=() STORED_UPDATED=() STORED_RSIG=() STORED_PROP=()
if [[ $FULL == 0 && -f $STATE_FILE ]]; then
  if jq -e '.items | type == "object"' "$STATE_FILE" >/dev/null 2>&1; then
    while IFS=$'\t' read -r k st up rs prop; do
      STORED_STATE["$k"]="$st"
      STORED_UPDATED["$k"]="$up"
      STORED_RSIG["$k"]="$rs"
      STORED_PROP["$k"]="$prop"
    done < <(jq -r '.items | to_entries[] | [.key, .value.state, .value.updatedAt, .value.repoSig, .value.proposed] | @tsv' "$STATE_FILE" 2>/dev/null)
    log "incremental state: ${#STORED_PROP[@]} stored item(s) loaded"
  else
    log "incremental state unreadable/corrupt — full recompute this pass"
  fi
fi
NEW_STATE_TSV="$TMPD/new-state.tsv"
: >"$NEW_STATE_TSV"

# ------------------------------------------------------- per-repo signal caches
repo_key() { echo "$1" | tr '/.' '__'; }

fetch_repo_signals() { # $1 = owner/repo → fills $TMPD/<key>.prs.json, $TMPD/<key>.branches.txt
  local repo="$1" key owner name
  key="$(repo_key "$repo")"
  owner="${repo%%/*}"
  name="${repo##*/}"
  if [[ ! -f "$TMPD/$key.prs.json" ]]; then
    ghn api graphql \
      -f query='query($owner:String!,$name:String!){repository(owner:$owner,name:$name){pullRequests(states:OPEN,first:100){nodes{number isDraft reviewDecision headRefName title bodyText closingIssuesReferences(first:10){nodes{number}}}}}}' \
      -f owner="$owner" -f name="$name" 2>/dev/null |
      jq '[.data.repository.pullRequests.nodes[] | {number, isDraft, reviewDecision, headRefName, title, body: (.bodyText // ""), closing: [.closingIssuesReferences.nodes[].number]}]' \
        >"$TMPD/$key.prs.json" || echo '[]' >"$TMPD/$key.prs.json"
  fi
  if [[ ! -f "$TMPD/$key.branches.txt" ]]; then
    ghn api "repos/$repo/branches?per_page=100" --paginate -q '.[].name' 2>/dev/null >"$TMPD/$key.branches.txt" || : >"$TMPD/$key.branches.txt"
  fi
}

repo_signal_hash() { # $1 = repo → sha256 over the repo's PR + branch signals
  local key
  key="$(repo_key "$1")"
  {
    jq -cS . "$TMPD/$key.prs.json" 2>/dev/null
    cat "$TMPD/$key.branches.txt" 2>/dev/null
  } | sha256sum | cut -d' ' -f1
}

# ------------------------------------------- batched per-issue signals (GraphQL)
# fetch_issue_signals <repo> <light|heavy> <num...>
# Merges into $TMPD/<key>.issues.json: { "<num>": {state, updatedAt, xref?} }.
# light = state+updatedAt only; heavy = + timeline cross-referenced PR numbers.
# Returns non-zero (and marks the repo batch-broken) if the query fails.
# BATCH_FAIL_REASON[$key] records "limit" vs "error" for the last failure,
# so the caller can refuse the legacy per-item fallback on rate limits
# (2026-11-08 repair: the fallback on a shared-bucket limit is what blew
# the 1500s pass timeout — 2 REST calls/item × ~500 items, all failing).
declare -A BATCH_FAIL_REASON=()
fetch_issue_signals() {
  local repo="$1" kind="$2"
  shift 2
  local key owner name
  key="$(repo_key "$repo")"
  owner="${repo%%/*}"
  name="${repo##*/}"
  [[ $# -gt 0 ]] || return 0
  # Chunked at 40 issues per query (2026-11-05): one aliased field per issue
  # plus timelineItems per issue on heavy queries blew GitHub's GraphQL
  # complexity limit for the ~330-item code repo, silently degrading every
  # pass to the legacy per-item REST path. Any slice failure keeps the old
  # semantics: the caller falls the whole repo back to legacy.
  local -a _all=("$@") _slice=()
  local _start
  for ((_start = 0; _start < ${#_all[@]}; _start += 40)); do
    _slice=("${_all[@]:_start:40}")
    local q alias_list=() n
    for n in "${_slice[@]}"; do
      if [[ $kind == "heavy" ]]; then
        alias_list+=("i_${n}: issue(number:${n}){ state updatedAt timelineItems(itemTypes:[CROSS_REFERENCED_EVENT], first:100){ nodes { ... on CrossReferencedEvent { source { ... on PullRequest { number } } } } } }")
      else
        alias_list+=("i_${n}: issue(number:${n}){ state updatedAt }")
      fi
    done
    q="query(\$owner:String!,\$name:String!){repository(owner:\$owner,name:\$name){ $(
      IFS=' '
      echo "${alias_list[*]}"
    ) }}"
    local out="$TMPD/$key.issues-$kind.raw.$_start.json"
    if ! ghn api graphql -f query="$q" -f owner="$owner" -f name="$name" >"$out" 2>"$out.err" ||
      ! jq -e '.data.repository' "$out" >/dev/null 2>&1; then
      if is_limit "$(cat "$out" "$out.err" 2>/dev/null)"; then
        BATCH_FAIL_REASON["$key"]="limit"
        log "batched issue query RATE-LIMITED for $repo ($kind) — fallback gated (see caller)"
      else
        BATCH_FAIL_REASON["$key"]="error"
        log "batched issue query failed for $repo ($kind) — legacy per-item fallback for this repo"
      fi
      return 1
    fi
    local mapped="$TMPD/$key.issues-$kind.$_start.json"
    if [[ $kind == "heavy" ]]; then
      jq '.data.repository | to_entries
        | map(select(.key | startswith("i_")))
        | map({ key: (.key[2:]),
                value: (if .value == null then null else
                          { state: .value.state, updatedAt: .value.updatedAt,
                            xref: [(.value.timelineItems.nodes // [])[] | .source | select(has("number")) | .number] | unique }
                        end) })
        | from_entries' "$out" >"$mapped"
    else
      jq '.data.repository | to_entries
        | map(select(.key | startswith("i_")))
        | map({ key: (.key[2:]),
                value: (if .value == null then null else
                          { state: .value.state, updatedAt: .value.updatedAt }
                        end) })
        | from_entries' "$out" >"$mapped"
    fi
    local cur="$TMPD/$key.issues.json"
    [[ -f $cur ]] || echo '{}' >"$cur"
    jq -s '.[0] * .[1]' "$cur" "$mapped" >"$cur.tmp" && mv "$cur.tmp" "$cur"
  done
}

num_token_match() { # $1=text $2=number → 0 if number appears bounded by non-digits
  grep -Eq "(^|[^0-9])$2([^0-9]|$)" <<<"$1"
}

# Shared PR/branch matching over the cached repo signals.
# $1=repo $2=num $3=xref(newline-separated PR numbers, may be empty) → status
match_from_signals() {
  local repo="$1" num="$2" xref="$3" key refprs reviewprs branch_hit
  key="$(repo_key "$repo")"
  refprs="$(jq -r --argjson n "$num" --arg xref "$xref" '
    ($xref | split("\n") | map(select(length>0) | tonumber)) as $x
    | .[] | select(
        (.number as $pn | $x | index($pn))
        or (.closing | index($n))
        or (.headRefName | test("(^|[^0-9])" + ($n|tostring) + "([^0-9]|$)"))
        or ((.title + "\n" + .body) | test("(^|[^0-9#])#" + ($n|tostring) + "([^0-9]|$)"))
      ) | .number' "$TMPD/$key.prs.json" | sort -u)"
  reviewprs="$(jq -r --arg nums "$refprs" '
    ($nums | split("\n") | map(select(length>0) | tonumber)) as $r
    | [.[] | select(.number as $pn | $r | index($pn)) | select(.isDraft == false)] | length' "$TMPD/$key.prs.json")"

  if [[ ${reviewprs:-0} -gt 0 ]]; then
    echo "In Review"
    return
  fi
  if [[ -n $refprs ]]; then
    echo "In Progress"
    return
  fi

  branch_hit=0
  while IFS= read -r br; do
    [[ -n $br ]] || continue
    if num_token_match "$br" "$num"; then
      branch_hit=1
      break
    fi
  done <"$TMPD/$key.branches.txt"
  if [[ $branch_hit == 1 ]]; then
    echo "In Progress"
    return
  fi

  echo "Todo"
}

propose_status_batched() { # $1=repo $2=num → echoes proposed status (batched data)
  local repo="$1" num="$2" key state xref
  key="$(repo_key "$repo")"
  state="$(jq -r --arg n "$num" '.[$n].state // "UNKNOWN"' "$TMPD/$key.issues.json")"
  if [[ $state == "CLOSED" ]]; then
    echo "Done"
    return
  fi
  if [[ $state != "OPEN" ]]; then
    echo "UNKNOWN"
    return
  fi
  xref="$(jq -r --arg n "$num" '(.[$n].xref // []) | .[]' "$TMPD/$key.issues.json")"
  match_from_signals "$repo" "$num" "$xref"
}

propose_status_legacy() { # $1=repo $2=num → echoes proposed status (per-item REST; fallback)
  local repo="$1" num="$2" state xref
  state="$(ghn issue view "$num" --repo "$repo" --json state -q .state 2>/dev/null || echo UNKNOWN)"
  if [[ $state == "CLOSED" ]]; then
    echo "Done"
    return
  fi
  if [[ $state != "OPEN" ]]; then
    echo "UNKNOWN"
    return
  fi
  fetch_repo_signals "$repo"
  xref="$(ghn api "repos/$repo/issues/$num/timeline?per_page=100" --paginate 2>/dev/null |
    jq -r '[.[] | select(.event=="cross-referenced") | .source.issue | select(.pull_request != null) | .number] | unique | .[]' 2>/dev/null)"
  match_from_signals "$repo" "$num" "$xref"
}

# ------------------------------------------------------------- prepare per-repo
ITEMS_TSV="$TMPD/items.tsv"
jq -r '.items[] | [.id, (.content.repository // ""), (.content.number // "" | tostring), (.status // "UNSET")] | @tsv' <<<"$ITEMS_JSON" >"$ITEMS_TSV"

declare -A REPO_RSIG=() REPO_BATCH=() REPO_FROZEN=()
# Legacy per-item fallback cap (2026-11-08 repair): the fallback costs 2
# REST calls per item against the same possibly-limited bucket. Above this
# many items in a repo — or whenever the batch failure WAS the rate limit —
# the repo is FROZEN for this pass instead: items keep their stored
# proposals/state (no verdict churn, no REST storm) and the pass completes.
FALLBACK_MAX=40
REPOS_PRESENT="$(cut -f2 "$ITEMS_TSV" | grep -v '^$' | sort -u)"
while IFS= read -r repo; do
  [[ -n $repo ]] || continue
  key="$(repo_key "$repo")"
  fetch_repo_signals "$repo"
  REPO_RSIG["$key"]="$(repo_signal_hash "$repo")"
  mapfile -t nums < <(awk -F'\t' -v r="$repo" '$2==r && $3!="" && $3!="null" {print $3}' "$ITEMS_TSV")
  if fetch_issue_signals "$repo" light "${nums[@]}"; then
    REPO_BATCH["$key"]=1
    # Heavy (timeline) fetch only for items that cannot reuse a stored
    # proposal: new, issue state/updatedAt changed, repo signals changed,
    # or no stored proposal.
    heavy=()
    for n in "${nums[@]}"; do
      k="$repo#$n"
      istate="$(jq -r --arg n "$n" '.[$n].state // ""' "$TMPD/$key.issues.json")"
      iupd="$(jq -r --arg n "$n" '.[$n].updatedAt // ""' "$TMPD/$key.issues.json")"
      if [[ -z ${STORED_PROP[$k]:-} || $istate != "${STORED_STATE[$k]:-}" ||
        $iupd != "${STORED_UPDATED[$k]:-}" || ${REPO_RSIG[$key]} != "${STORED_RSIG[$k]:-}" ]]; then
        heavy+=("$n")
      fi
    done
    if [[ ${#heavy[@]} -gt 0 ]]; then
      if ! fetch_issue_signals "$repo" heavy "${heavy[@]}"; then
        if [[ ${BATCH_FAIL_REASON[$key]:-} == "limit" || ${#nums[@]} -gt $FALLBACK_MAX ]]; then
          REPO_FROZEN["$key"]=1
          log "repo $repo FROZEN this pass (heavy fetch failed: ${BATCH_FAIL_REASON[$key]:-error}; ${#nums[@]} items > fallback cap $FALLBACK_MAX or rate-limited) — stored proposals reused, no legacy REST storm"
        else
          REPO_BATCH["$key"]=0
        fi
      fi
    fi
  elif [[ ${BATCH_FAIL_REASON[$key]:-} == "limit" || ${#nums[@]} -gt $FALLBACK_MAX ]]; then
    REPO_FROZEN["$key"]=1
    log "repo $repo FROZEN this pass (light fetch failed: ${BATCH_FAIL_REASON[$key]:-error}; ${#nums[@]} items) — stored proposals reused, no legacy REST storm"
  else
    REPO_BATCH["$key"]=0
  fi
done <<<"$REPOS_PRESENT"

# ------------------------------------------------------------------- proposals
PROPOSALS="$TMPD/proposals.tsv" # rank \t repo \t number \t item_id \t from \t to
: >"$PROPOSALS"
PROJECTED_STATUS_TSV="$TMPD/projected-status.tsv" # repo#number \t status from existing signals
: >"$PROJECTED_STATUS_TSV"
UNCHANGED=0
SKIPPED=0
REUSED=0
RECOMPUTED=0
while IFS=$'\t' read -r item_id repo num status; do
  if [[ -z $num || $num == "null" ]]; then
    log "SKIP item $item_id (draft or non-issue content)"
    SKIPPED=$((SKIPPED + 1))
    continue
  fi
  key="$(repo_key "$repo")"
  k="$repo#$num"
  proposed=""
  if [[ ${REPO_FROZEN[$key]:-0} == 1 ]]; then
    # Frozen repo (2026-11-08 repair): batch fetch failed and the legacy
    # fallback is gated off — reuse the stored proposal verbatim, carry
    # the stored state forward so the state file stays complete, and let
    # the normal KEEP/MOVE comparison run (a stored proposal that differs
    # from the live board still produces a write this pass).
    proposed="${STORED_PROP[$k]:-}"
    if [[ -z $proposed ]]; then
      log "SKIP $repo#$num (repo frozen, no stored proposal)"
      printf '%s\tUNKNOWN\n' "$k" >>"$PROJECTED_STATUS_TSV"
      SKIPPED=$((SKIPPED + 1))
      continue
    fi
    REUSED=$((REUSED + 1))
    printf '%s\t%s\t%s\t%s\t%s\n' "$k" "${STORED_STATE[$k]}" "${STORED_UPDATED[$k]}" "${STORED_RSIG[$k]}" "$proposed" >>"$NEW_STATE_TSV"
  elif [[ ${REPO_BATCH[$key]:-0} == 1 ]]; then
    istate="$(jq -r --arg n "$num" '.[$n].state // ""' "$TMPD/$key.issues.json")"
    iupd="$(jq -r --arg n "$num" '.[$n].updatedAt // ""' "$TMPD/$key.issues.json")"
    if [[ -n ${STORED_PROP[$k]:-} && $istate == "${STORED_STATE[$k]:-}" &&
      $iupd == "${STORED_UPDATED[$k]:-}" && ${REPO_RSIG[$key]} == "${STORED_RSIG[$k]:-}" ]]; then
      proposed="${STORED_PROP[$k]}"
      REUSED=$((REUSED + 1))
    else
      proposed="$(propose_status_batched "$repo" "$num")"
      RECOMPUTED=$((RECOMPUTED + 1))
    fi
    # Record fresh state for every readable item (reused or recomputed).
    if [[ $proposed != "UNKNOWN" && -n $istate ]]; then
      printf '%s\t%s\t%s\t%s\t%s\n' "$k" "$istate" "$iupd" "${REPO_RSIG[$key]}" "$proposed" >>"$NEW_STATE_TSV"
    fi
  else
    proposed="$(propose_status_legacy "$repo" "$num")"
    RECOMPUTED=$((RECOMPUTED + 1))
  fi
  printf '%s\t%s\n' "$k" "$proposed" >>"$PROJECTED_STATUS_TSV"
  if [[ $proposed == "UNKNOWN" ]]; then
    log "SKIP $repo#$num (issue state unreadable)"
    SKIPPED=$((SKIPPED + 1))
    continue
  fi
  if [[ $proposed == "$status" ]]; then
    UNCHANGED=$((UNCHANGED + 1))
    printf 'KEEP  %-28s #%-6s %s\n' "$repo" "$num" "$status"
  else
    case "$proposed" in
    Done) rank=0 ;; In\ Review) rank=1 ;; In\ Progress) rank=2 ;; *) rank=3 ;;
    esac
    printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$rank" "$repo" "$num" "$item_id" "$status" "$proposed" >>"$PROPOSALS"
    printf 'MOVE  %-28s #%-6s %s -> %s\n' "$repo" "$num" "$status" "$proposed"
  fi
done <"$ITEMS_TSV"

# Horizon assignments consume the same fresh issue/PR/branch status verdicts
# as this reconciliation pass, including unchanged statuses. Unknown/frozen
# verdicts stay unknown instead of falling back to a stale Project Status.
PROJECTED_STATUS_JSON="$(jq -Rn '[inputs | split("\t") | {key: .[0], value: .[1]}] | from_entries' "$PROJECTED_STATUS_TSV")"
CLASSIFIED_ITEMS_JSON="$(jq --argjson statuses "$PROJECTED_STATUS_JSON" '
  .items |= map(
    if (.content.repository? != null and .content.number? != null) then
      (.content.repository + "#" + (.content.number|tostring)) as $key
      | . + {status: ($statuses[$key] // "UNKNOWN")}
    else . end
  )' <<<"$ITEMS_JSON")"
HORIZON_PROPOSAL_JSON="$(project4_horizon_proposals_json "$CLASSIFIED_ITEMS_JSON")"
project4_horizon_proposal_report "$HORIZON_PROPOSAL_JSON"
DATE_PROPOSALS_TSV="$TMPD/date-proposals.tsv"
: >"$DATE_PROPOSALS_TSV"
project4_date_proposal_report "$CLASSIFIED_ITEMS_JSON" "$PROPOSAL_DATE" "$HORIZON_PROPOSAL_JSON" "$DATE_PROPOSALS_TSV"

PENDING="$(wc -l <"$PROPOSALS" | tr -d ' ')"
log "proposals: $PENDING change(s), $UNCHANGED unchanged, $SKIPPED skipped ($REUSED reused from state, $RECOMPUTED recomputed)"

# ------------------------------------------------------------- persist state
# Atomic replace; only reached when the proposal phase completed in full.
jq -Rn --arg ts "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
  '{version: 1, updatedAt: $ts, items: ([inputs | split("\t") | {key: .[0], value: {state: .[1], updatedAt: .[2], repoSig: .[3], proposed: .[4]}}] | from_entries)}' \
  "$NEW_STATE_TSV" >"$TMPD/state.json"
if jq -e '.items | type == "object"' "$TMPD/state.json" >/dev/null 2>&1; then
  cp "$TMPD/state.json" "$STATE_FILE.tmp" && mv "$STATE_FILE.tmp" "$STATE_FILE"
else
  log "WARNING: new state failed validation — previous state file left in place"
fi

# ----------------------------------------------------------------------- apply
# Ladder per write: fleet gh rotation (inside the call) -> outbox.
APPLIED=0
ADDED=0
WRITES_USED=0
LIMITED=0
FORCE_FIRED=0
EDIT_ERR=""
edit_item() { # $1=item_id $2=field_id $3=option_id; err text lands in $EDIT_ERR
  local out
  if [[ ${RECONCILE_FORCE_LIMIT:-0} == 1 && $FORCE_FIRED == 0 ]]; then
    FORCE_FIRED=1
    EDIT_ERR="GraphQL: API rate limit exceeded (RECONCILE_FORCE_LIMIT test hook)"
    return 1
  fi
  out="$(ghp project item-edit --id "$1" --project-id "$PROJECT_ID" \
    --field-id "$2" --single-select-option-id "$3" 2>&1 >/dev/null)" && return 0
  EDIT_ERR="$out"
  return 1
}
DATE_EDIT_ERR=""
apply_date_field() { # $1=item_id $2=field_id $3=YYYY-MM-DD; only the caller's apply path invokes this
  local out
  out="$(ghp project item-edit --id "$1" --project-id "$PROJECT_ID" \
    --field-id "$2" --date "$3" 2>&1 >/dev/null)" && return 0
  DATE_EDIT_ERR="$out"
  if is_limit "$DATE_EDIT_ERR"; then LIMITED=1; fi
  return 1
}
fetch_current_date_values() { # $1=DATE-PROPOSE TSV; returns item_id -> current Start/Target values
  local proposal_file="$1" ids_inline query response chunk_values current='{}' offset
  local -a item_ids=() chunk=()
  mapfile -t item_ids < <(cut -f1 "$proposal_file" | grep -v '^$' | sort -u)
  if [[ ${#item_ids[@]} -eq 0 ]]; then
    printf '{}\n'
    return 0
  fi
  for ((offset = 0; offset < ${#item_ids[@]}; offset += 100)); do
    chunk=("${item_ids[@]:offset:100}")
    ids_inline="$(printf '%s\n' "${chunk[@]}" | jq -R . | paste -sd, -)"
    query="query { nodes(ids: [$ids_inline]) { ... on ProjectV2Item { id startValue:fieldValueByName(name:\"Start date\"){... on ProjectV2ItemFieldDateValue{date}} targetValue:fieldValueByName(name:\"Target date\"){... on ProjectV2ItemFieldDateValue{date}} } } }"
    response="$(ghp api graphql -f query="$query" 2>"$TMPD/date-preflight.err")" || {
      log "DATE-PREFLIGHT failed to re-read current Project dates: $(head -c 200 "$TMPD/date-preflight.err")"
      return 1
    }
    jq -e '.data.nodes | type == "array"' <<<"$response" >/dev/null 2>&1 || {
      log "DATE-PREFLIGHT returned malformed Project date data"
      return 1
    }
    chunk_values="$(jq -c '[.data.nodes[] | select(.id != null) | {key:.id,value:{start_date:(.startValue.date // ""),target_date:(.targetValue.date // "")}}] | from_entries' <<<"$response")"
    current="$(jq -cn --argjson a "$current" --argjson b "$chunk_values" '$a * $b')" || return 1
  done
  printf '%s\n' "$current"
}
FIELD_FAILED=0
apply_field() { # $1=item $2=field_id $3=option_id $4=queue-json $5=desc
  # 0 = landed live; 1 = queued (FIELD_FAILED=0) or hard-failed (FIELD_FAILED=1)
  local item_id="$1" field_id="$2" option_id="$3" qjson="$4" desc="$5"
  FIELD_FAILED=0
  if [[ $LIMITED == 1 ]]; then
    queue_write "$qjson"
    log "QUEUED  $desc (rate limit — to outbox)"
    return 1
  fi
  if edit_item "$item_id" "$field_id" "$option_id"; then return 0; fi
  if is_limit "$EDIT_ERR"; then
    # fleet gh already rotated through every identity inside the
    # failed call — a limit here means every bucket is spent; queue.
    LIMITED=1
    queue_write "$qjson"
    log "QUEUED  $desc (rate limit — to outbox)"
    return 1
  fi
  FIELD_FAILED=1
  log "FAILED  $desc (gh project item-edit error: ${EDIT_ERR:0:160})"
  return 1
}

if [[ $MODE == "apply" && $PENDING -gt 0 ]]; then
  while IFS=$'\t' read -r _rank repo num item_id from to; do
    qjson="$(jq -nc --arg i "$item_id" --arg iss "$repo#$num" --arg f "$from" --arg t "$to" \
      '{op:"set-status", item_id:$i, issue:$iss, field:"Status", from:$f, to:$t}')"
    if apply_field "$item_id" "$STATUS_FIELD_ID" "${OPTION_ID[$to]}" "$qjson" "$repo#$num $from -> $to"; then
      log "APPLIED $repo#$num $from -> $to"
      APPLIED=$((APPLIED + 1))
    fi
    [[ $FIELD_FAILED == 0 ]] && WRITES_USED=$((WRITES_USED + 1))
  done < <(sort -t$'\t' -k1,1n "$PROPOSALS")
  log "applied $APPLIED of $PENDING proposal(s) live; $QUEUED write(s) queued so far"
elif [[ $MODE == "apply" ]]; then
  log "nothing to apply"
fi

# Date writes stay in this single writer only. Dry-run never invokes the
# Project client. If the existing Status writer hit a rate limit, leave all
# dates for the next scheduled pass; DATE writes have no outbox operation yet.
if [[ $MODE != "apply" ]]; then
  project4_apply_date_proposals "$MODE" "$DATE_PROPOSALS_TSV" "$START_DATE_FIELD_ID" "$TARGET_DATE_FIELD_ID" apply_date_field
elif [[ $DATE_FIELDS_AVAILABLE != 1 ]]; then
  log "DATE-APPLY deferred: required Project date field is missing"
elif [[ $LIMITED == 1 ]]; then
  log "DATE-APPLY deferred: Status synchronization reached its Project rate limit; next scheduled pass will retry"
elif [[ ! -s $DATE_PROPOSALS_TSV ]]; then
  project4_apply_date_proposals "$MODE" "$DATE_PROPOSALS_TSV" "$START_DATE_FIELD_ID" "$TARGET_DATE_FIELD_ID" apply_date_field
else
  if DATE_CURRENT_VALUES_JSON="$(fetch_current_date_values "$DATE_PROPOSALS_TSV")"; then
    DATE_SAFE_PROPOSALS_TSV="$TMPD/date-proposals-safe.tsv"
    DATE_PREFLIGHT_SUMMARY="$(project4_filter_unset_date_plan "$DATE_PROPOSALS_TSV" "$DATE_CURRENT_VALUES_JSON" "$DATE_SAFE_PROPOSALS_TSV")"
    log "$DATE_PREFLIGHT_SUMMARY"
    if ! project4_apply_date_proposals "$MODE" "$DATE_SAFE_PROPOSALS_TSV" "$START_DATE_FIELD_ID" "$TARGET_DATE_FIELD_ID" apply_date_field; then
      log "DATE-APPLY halted after Project field error: ${DATE_EDIT_ERR:0:160}; next scheduled pass will retry"
    fi
  else
    log "DATE-APPLY deferred: current date values could not be read; next scheduled pass will retry"
  fi
fi

# ------------------------------------------- auto-add discovery + apply
try_add() { ghp project item-add "$PROJECT_NUMBER" --owner "$ORG" --url "$1" --format json 2>&1; }
add_and_set() { # $1=repo $2=num $3=kind — live add + field sets, else queue
  local repo="$1" num="$2" kind="$3" out rc new_id qjson
  if [[ $LIMITED == 1 ]]; then
    qjson="$(jq -nc --arg r "$repo" --argjson n "$num" --arg k "$kind" \
      '{op:"add-issue", repo:$r, number:$n, status:"Todo", kind:$k, content_id:null}')"
    queue_write "$qjson"
    log "QUEUED-ADD $repo#$num kind=$kind (rate limit — to outbox)"
    WRITES_USED=$((WRITES_USED + 1))
    return
  fi
  if [[ ${RECONCILE_FORCE_LIMIT:-0} == 1 && $FORCE_FIRED == 0 ]]; then
    # Test hook (see edit_item): the first live add also simulates the limit,
    # so a forced run queues EVERYTHING and lands nothing live.
    FORCE_FIRED=1
    LIMITED=1
    qjson="$(jq -nc --arg r "$repo" --argjson n "$num" --arg k "$kind" \
      '{op:"add-issue", repo:$r, number:$n, status:"Todo", kind:$k, content_id:null}')"
    queue_write "$qjson"
    log "QUEUED-ADD $repo#$num kind=$kind (rate limit — to outbox)"
    WRITES_USED=$((WRITES_USED + 1))
    return
  fi
  out="$(try_add "https://github.com/$repo/issues/$num")"
  rc=$?
  if [[ $rc -ne 0 ]]; then
    if is_limit "$out"; then
      LIMITED=1
      qjson="$(jq -nc --arg r "$repo" --argjson n "$num" --arg k "$kind" \
        '{op:"add-issue", repo:$r, number:$n, status:"Todo", kind:$k, content_id:null}')"
      queue_write "$qjson"
      log "QUEUED-ADD $repo#$num kind=$kind (rate limit — to outbox)"
      WRITES_USED=$((WRITES_USED + 1))
    else
      log "FAILED-ADD $repo#$num (gh project item-add error: ${out:0:160})"
    fi
    return
  fi
  new_id="$(jq -r '.id // empty' <<<"$out")"
  if [[ -z $new_id ]]; then
    log "FAILED-ADD $repo#$num (item-add returned no item id; next pass syncs it if it landed)"
    return
  fi
  ADDED=$((ADDED + 1))
  WRITES_USED=$((WRITES_USED + 1))
  log "ADDED   $repo#$num (item $new_id, kind $kind)"
  qjson="$(jq -nc --arg i "$new_id" --arg iss "$repo#$num" \
    '{op:"set-status", item_id:$i, issue:$iss, field:"Status", from:"UNSET", to:"Todo"}')"
  if apply_field "$new_id" "$STATUS_FIELD_ID" "${OPTION_ID[Todo]}" "$qjson" "$repo#$num (new) Status -> Todo"; then
    log "APPLIED $repo#$num (new) Status -> Todo"
  fi
  if [[ -n $KIND_FIELD_ID && -n ${KIND_OPTION_ID[$kind]:-} ]]; then
    qjson="$(jq -nc --arg i "$new_id" --arg iss "$repo#$num" --arg t "$kind" \
      '{op:"set-status", item_id:$i, issue:$iss, field:"Kind", from:"UNSET", to:$t}')"
    if apply_field "$new_id" "$KIND_FIELD_ID" "${KIND_OPTION_ID[$kind]}" "$qjson" "$repo#$num (new) Kind -> $kind"; then
      log "APPLIED $repo#$num (new) Kind -> $kind"
    fi
  fi
}

echo "--- auto-add (gate labels: ${GATE_LABELS[*]}) ---"
for repo in "${DISCOVERY_REPOS[@]}"; do
  present_labels="$(ghn label list --repo "$repo" --limit 200 --json name -q '.[].name' 2>/dev/null)"
  missing=()
  for lbl in "${GATE_LABELS[@]}"; do
    grep -Fxq "$lbl" <<<"$present_labels" || missing+=("$lbl")
  done
  if [[ ${#missing[@]} -gt 0 ]]; then
    echo "$repo: MISSING gate labels: ${missing[*]} (discovery skipped)"
    continue
  fi
  discovered="$TMPD/disc-$(repo_key "$repo").txt"
  : >"$discovered"
  epic_set="$TMPD/disc-$(repo_key "$repo").epic.txt"
  : >"$epic_set"
  for lbl in "${GATE_LABELS[@]}"; do
    ghn issue list --repo "$repo" --label "$lbl" --state open --limit 100 --json number -q '.[].number' 2>/dev/null >>"$discovered"
    [[ $lbl == "epic" ]] && ghn issue list --repo "$repo" --label "$lbl" --state open --limit 100 --json number -q '.[].number' 2>/dev/null >>"$epic_set"
  done
  sort -u "$discovered" -o "$discovered"
  sort -u "$epic_set" -o "$epic_set"
  in_project="$(jq -r --arg r "$repo" '.items[] | select(.content.repository==$r) | .content.number' <<<"$ITEMS_JSON" | sort -u)"
  new_count=0
  already=0
  while IFS= read -r n; do
    [[ -n $n ]] || continue
    if grep -Fxq "$n" <<<"$in_project"; then
      already=$((already + 1))
    else
      new_count=$((new_count + 1))
      echo "$repo#$n labeled, not a project item yet"
      if [[ $MODE == "apply" ]]; then
        kind="Task"
        grep -Fxq "$n" <<<"$epic_set" && kind="Epic"
        add_and_set "$repo" "$n" "$kind"
      fi
    fi
  done <"$discovered"
  total_labeled="$(grep -c . "$discovered" 2>/dev/null || true)"
  echo "$repo: gate labels present; labeled open issues: ${total_labeled:-0}, already items: $already, new candidates: $new_count"
done

flush_queue
log "done (mode=$MODE, applied=$APPLIED, added=$ADDED, queued=$QUEUED, pending=$PENDING)"
