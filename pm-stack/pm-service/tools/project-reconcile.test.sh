#!/usr/bin/env bash
# project-reconcile.test.sh — fixture tests for the writer-of-record
# lease guard in project-reconcile.sh (code#19441, parent #12831).
#
# Oracle: the #19441 acceptance criteria —
#   1. With a fixture lease naming the hosted writer,
#      `project-reconcile.sh --apply` makes zero Project write calls
#      and still emits its drift report.
#   2. With a fixture lease naming the laptop incumbent, `--apply`
#      behavior is byte-for-byte the pre-guard behavior on the same
#      fixture inputs (same writes, same report; the guard's own
#      header line is the only permitted difference).
#   3. The lease read fails closed: an unreadable or malformed lease
#      leaves the script in verifier mode, never in apply mode.
# No GitHub or Project is touched: `fleet`, `gh`, and `node` are
# replaced by PATH stubs. Project reads use canned fixtures, hosted
# sync requests are recorded, and raw Project item-edit/item-add calls
# are treated as failures. The real checked-in project4-*.sh helpers
# run in the fixture bundle; calendar, date protection, and parent Area
# mapping are checked against the documented #1219/#3860 contracts.
# Epic discovery oracle (#10972): label membership determines Kind, and
# discovery's union adds each issue once even when gate labels overlap.
#
# Run from anywhere: bash pm-stack/pm-service/tools/project-reconcile.test.sh
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RECONCILE="$SCRIPT_DIR/project-reconcile.sh"
BASH_BIN="${BASH:-$(command -v bash)}"

TMP_BASE="${TMPDIR:-/tmp}"
TMP="$(mktemp -d "$TMP_BASE/project-reconcile-test.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT

FAILURES=0
pass() { printf 'ok - %s\n' "$1"; }
fail() {
  printf 'FAIL - %s\n' "$1"
  FAILURES=$((FAILURES + 1))
}

# ------------------------------------------------------------ fixtures
BIN="$TMP/bin"
FIX="$TMP/fix"
APP="$TMP/app"
mkdir -p "$BIN" "$FIX" "$APP"

cat >"$FIX/fields.json" <<'JSON'
{"fields":[
 {"name":"Status","id":"F_STATUS","options":[
   {"name":"Todo","id":"O_TODO"},{"name":"In Progress","id":"O_PROG"},
   {"name":"In Review","id":"O_REV"},{"name":"Done","id":"O_DONE"}]},
 {"name":"Start date","id":"F_START"},
 {"name":"Target date","id":"F_TARGET"},
 {"name":"Kind","id":"F_KIND","options":[
   {"name":"Task","id":"O_TASK"},{"name":"Epic","id":"O_EPIC"}]}
]}
JSON

# One board item: issue 424242 sits at Status=Todo on the board while
# the issue itself is CLOSED, so every run computes one drift proposal
# (Todo -> Done) — a write in apply mode, a report-only MOVE in
# verifier/dry-run mode.
cat >"$FIX/items.json" <<'JSON'
{"data":{"organization":{"projectV2":{"items":{
 "totalCount":1,
 "pageInfo":{"hasNextPage":false,"endCursor":"cur1"},
 "nodes":[{"id":"PVTI_1","statusValue":{"name":"Todo"},
   "content":{"number":424242,
     "repository":{"nameWithOwner":"developing-today/code"}}}]}}}}}
JSON

cat >"$FIX/prs.json" <<'JSON'
{"data":{"repository":{"pullRequests":{"nodes":[]}}}}
JSON

cat >"$FIX/issue.json" <<'JSON'
{"data":{"repository":{"i_424242":{
  "state":"CLOSED","updatedAt":"2026-12-03T00:00:00Z",
  "timelineItems":{"nodes":[]}}}}}
JSON

# One stub body serves both `fleet gh ...` and `gh ...`.
cat >"$BIN/ghlike" <<'STUB'
#!/usr/bin/env bash
# Fixture stub: canned reads and a trap for remaining raw Project writes.
set -uo pipefail
args="$*"
case "$1" in
  project)
    case "$2" in
      field-list) cat "$FIXTURE_DIR/fields.json" ;;
      item-edit|item-add) echo "RAW_PROJECT_WRITE $args" >> "$RECONCILE_TEST_CALLS" ;;
      *) echo "stub: unhandled project call: $args" >&2; exit 1 ;;
    esac ;;
  api)
    if [[ "$args" == *projectV2* ]]; then cat "$FIXTURE_DIR/items.json";
    elif [[ "$args" == *pullRequests* ]]; then cat "$FIXTURE_DIR/prs.json";
    elif [[ "$args" == *"issue(number"* ]]; then cat "$FIXTURE_DIR/issue.json";
    elif [[ "$args" == *branches* ]]; then : ; # no branches
    else echo "stub: unhandled api call: $args" >&2; exit 1; fi ;;
  label) printf 'now\nnext\nepic\n' ;;
  issue)
    case "$2" in
      list)
        if [[ "$args" == *"--repo developing-today/code"* ]]; then
          if [[ ${RECONCILE_TEST_ADD:-0} == 1 && "$args" == *"--label now"* ]]; then
            printf '424243\n'
          elif [[ "$args" == *"--label epic"* ]]; then
            case ${RECONCILE_TEST_EPIC:-none} in
              only) printf '424244\n' ;;
              overlap) printf '424243\n' ;;
            esac
          fi
        fi
        ;;
      *) echo "stub: unhandled issue call: $args" >&2; exit 1 ;;
    esac ;;
  *) echo "stub: unhandled call: $args" >&2; exit 1 ;;
esac
STUB
cat >"$BIN/gh" <<'STUB'
#!/usr/bin/env bash
exec "$(dirname "${BASH_SOURCE[0]}")/ghlike" "$@"
STUB
cat >"$BIN/fleet" <<'STUB'
#!/usr/bin/env bash
# fleet gh <args> -> gh <args>; anything else is unhandled in fixtures.
[[ "${1:-}" == "gh" ]] || { echo "stub: unhandled fleet call: $*" >&2; exit 1; }
shift
exec "$(dirname "${BASH_SOURCE[0]}")/ghlike" "$@"
STUB
cat >"$BIN/node" <<'STUB'
#!/usr/bin/env bash
set -uo pipefail
args="$*"
[[ "${1:-}" == "--experimental-transform-types" ]] || { echo "stub: unhandled node call: $args" >&2; exit 1; }
shift
shift # script path
[[ "${1:-}" == "sync" && "${2:-}" == "project" ]] || { echo "stub: unhandled node command: $args" >&2; exit 1; }
shift 2
printf 'SYNC %s\n' "$*" >> "$RECONCILE_TEST_CALLS"
if [[ "$*" == *"--add-issue"* && -n ${RECONCILE_TEST_PARTIAL:-} ]]; then
  # Membership landed even if the response was lost or Kind failed.
  jq '.data.organization.projectV2.items |= (.totalCount = 2 | .nodes += [{id:"PVTI_NEW",statusValue:{name:"Todo"},content:{number:424243,repository:{nameWithOwner:"developing-today/code"}}}])' "$FIXTURE_DIR/items.json" > "$FIXTURE_DIR/items.tmp"
  mv "$FIXTURE_DIR/items.tmp" "$FIXTURE_DIR/items.json"
  if [[ $RECONCILE_TEST_PARTIAL == lost ]]; then exit 1; fi
  printf '%s\n' '{"counts":{"applied":1,"already":0,"failed":1},"results":[{"op":"add-issue","outcome":"added","item_id":"PVTI_NEW"},{"op":"set-status","outcome":"failed","error":"kind_failed"}]}'
  exit 1
elif [[ "$*" == *"--set-item-field"* ]]; then
  printf '%s\n' '{"counts":{"applied":1,"already":0,"failed":0},"results":[{"op":"set-status","outcome":"status_set","field":"Kind","to":"Task"}]}'
elif [[ "$*" == *"--add-issue"* ]]; then
  printf '%s\n' '{"counts":{"applied":2,"already":0,"failed":0},"results":[{"op":"add-issue","outcome":"added","item_id":"PVTI_NEW"},{"op":"set-status","outcome":"status_set","field":"Kind","to":"Task"}]}'
else
  printf '%s\n' '{"counts":{"applied":1,"already":0,"failed":0},"results":[{"op":"set-status","outcome":"status_set","field":"Status","from":"Todo","to":"Done"}]}'
fi
STUB
chmod +x "$BIN/ghlike" "$BIN/gh" "$BIN/fleet" "$BIN/node"

# Oracle: the canonical checkout must ship the entire runtime helper bundle;
# synthesized no-ops hid missing imports and bypassed calendar validation.
cp "$RECONCILE" "$APP/project-reconcile.sh"
for helper in project4-date-proposals.sh project4-area-proposals.sh; do
  if ! cp "$SCRIPT_DIR/$helper" "$APP/$helper"; then
    echo "FAIL - canonical runtime helper missing: $helper" >&2
    exit 1
  fi
done
source "$APP/project4-date-proposals.sh"
source "$APP/project4-area-proposals.sh"
# Oracle: #1219 calendar offsets and pair protection, not a second mapper.
for spec in 'Today 2026-12-03' 'Week 2026-12-10' 'Month 2027-01-02' 'Quarter 2027-03-03'; do
  read -r horizon target <<<"$spec"
  actual="$(project4_date_proposal Todo "$horizon" '' '' 2026-12-03)"
  if [[ $actual == $'PROPOSE\t'"$horizon"$'\t2026-12-03\t'"$target" ]]; then
    pass "real helper: $horizon calendar mapping"
  else
    fail "real helper: $horizon calendar mapping ($actual)"
  fi
done
if [[ $(project4_date_proposal Todo Today 2026-12-01 '' 2026-12-03) == $'SKIP\tprotected_dates' &&
$(project4_date_proposal Todo Today '' 2026-12-04 2026-12-03) == $'SKIP\tprotected_dates' &&
$(project4_date_proposal Done Today '' '' 2026-12-03) == $'SKIP\tdone' ]]; then
  pass 'real helper: either explicit date protects the pair; Done is skipped'
else
  fail 'real helper: date protection'
fi
# Oracle: only unset child Areas inherit from an explicit native parent.
area_result="$(project4_area_proposals_json '{"items":[
  {"id":"parent","area":"fleet-ops","content":{"repository":"o/r","number":1}},
  {"id":"child","content":{"repository":"o/r","number":2,"parent":{"repository":"o/r","number":1}}},
  {"id":"explicit","area":"lab-cluster","content":{"repository":"o/r","number":3,"parent":{"repository":"o/r","number":1}}},
  {"id":"orphan","content":{"repository":"o/r","number":4,"parent":{"repository":"o/r","number":99}}}
]}')"
if jq -e '.proposals == [{id:"child",child:"o/r#2",parent:"o/r#1",area:"fleet-ops"}]' <<<"$area_result" >/dev/null; then
  pass 'real helper: parent Area mapping preserves explicit children and ignores missing parents'
else
  fail "real helper: parent Area mapping ($area_result)"
fi
: >"$TMP/invalid-date.calls"
FIXTURE_DIR="$FIX" RECONCILE_TEST_CALLS="$TMP/invalid-date.calls" \
  PATH="$BIN:$PATH" PROJECT_RECONCILE_PROPOSAL_DATE="2026-02-30" \
  "$BASH_BIN" "$APP/project-reconcile.sh" --dry-run \
  >"$TMP/invalid-date.out" 2>"$TMP/invalid-date.err"
invalid_rc=$?
if [[ $invalid_rc == 2 && ! -s "$TMP/invalid-date.calls" ]] &&
  grep -q 'must be a real YYYY-MM-DD' "$TMP/invalid-date.err"; then
  pass 'invalid calendar date is refused before Project writes'
else
  fail "invalid calendar date (rc=$invalid_rc)"
fi

run_reconcile() { # $1 = case name; lease env prepared by the caller
  local name="$1" mode="${2:---apply}"
  rm -f "$APP/project-reconcile-state.json"
  : >"$TMP/$name.calls"
  FIXTURE_DIR="$FIX" RECONCILE_TEST_CALLS="$TMP/$name.calls" \
    PATH="$BIN:$PATH" PROJECT_RECONCILE_PROPOSAL_DATE="2026-12-03" \
    PROJECT_RECONCILE_STATE_FILE="${RECONCILE_TEST_STATE_PATH:-}" \
    RECONCILE_TEST_ADD="${RECONCILE_TEST_ADD:-0}" \
    RECONCILE_TEST_EPIC="${RECONCILE_TEST_EPIC:-none}" \
    "$BASH_BIN" "$APP/project-reconcile.sh" "$mode" \
    >"$TMP/$name.out" 2>"$TMP/$name.err"
  echo "$?" >"$TMP/$name.rc"
}

strip_volatile() { # timestamps + the guard's own header line
  sed -E -e 's/^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]+Z //' \
    -e '/^writer-lease guard:/d' "$1"
}

syncs_of() { grep -c '^SYNC ' "$1" || true; }
raw_project_writes_of() { grep -c '^RAW_PROJECT_WRITE ' "$1" || true; }
write_calls_of() { grep -Ec '^(SYNC|RAW_PROJECT_WRITE) ' "$1" || true; }

# ------------------------------------------- 0. baseline (pre-guard behavior)
# No lease source anywhere: no env var, no writer-lease.json beside the
# script. This is the pre-guard behavior the laptop-lease case must
# reproduce byte-for-byte.
unset PROJECT_RECONCILE_WRITER_LEASE_FILE
rm -f "$APP/writer-lease.json"
run_reconcile base
if [[ "$(cat "$TMP/base.rc")" == 0 && "$(syncs_of "$TMP/base.calls")" == 1 && "$(raw_project_writes_of "$TMP/base.calls")" == 0 ]] &&
  grep -q -- '--set-item-field PVTI_1=Status=Done' "$TMP/base.calls" &&
  grep -q 'MOVE.*#424242.*Todo -> Done' "$TMP/base.out"; then
  pass 'baseline: no lease source -> hosted sync applies the Status drift'
else
  fail "baseline: no lease source -> hosted sync applies Status (rc=$(cat "$TMP/base.rc"), syncs=$(syncs_of "$TMP/base.calls"), raw=$(raw_project_writes_of "$TMP/base.calls"); err: $(head -c 200 "$TMP/base.err"))"
fi

# State-path migration oracle: moving the scheduled caller must preserve
# its incremental state at the old, explicitly configured location.
STATE_OVERRIDE="$TMP/preserved-project-state.json"
RECONCILE_TEST_STATE_PATH="$STATE_OVERRIDE" run_reconcile state-override
if [[ "$(cat "$TMP/state-override.rc")" == 0 && -s "$STATE_OVERRIDE" &&
  ! -e "$APP/project-reconcile-state.json" ]]; then
  pass 'configured state path preserves reconciliation state outside the script directory'
else
  fail "configured state path (rc=$(cat "$TMP/state-override.rc"), override_exists=$(test -s "$STATE_OVERRIDE" && echo yes || echo no), default_exists=$(test -e "$APP/project-reconcile-state.json" && echo yes || echo no))"
fi

# An explicit state path must be absolute so the schedule runner cannot
# silently move the cache when its working directory changes.
RECONCILE_TEST_STATE_PATH="relative-state.json" run_reconcile relative-state-path
if [[ "$(cat "$TMP/relative-state-path.rc")" == 2 &&
  ! -s "$TMP/relative-state-path.calls" ]] &&
  grep -q 'PROJECT_RECONCILE_STATE_FILE must be an absolute path' "$TMP/relative-state-path.err"; then
  pass 'relative state override is refused before Project reads'
else
  fail "relative state override (rc=$(cat "$TMP/relative-state-path.rc"), calls=$(write_calls_of "$TMP/relative-state-path.calls"))"
fi

# ------------------------------------------- 1. hosted lease -> verifier
printf '%s' '{"boardId":"devtoday-main","writer":"hosted","epoch":2,"heartbeatAt":"2026-12-03T00:00:00Z"}' \
  >"$TMP/lease-hosted.json"
PROJECT_RECONCILE_WRITER_LEASE_FILE="$TMP/lease-hosted.json" run_reconcile hosted
if [[ "$(cat "$TMP/hosted.rc")" == 0 && "$(write_calls_of "$TMP/hosted.calls")" == 0 ]] &&
  grep -q 'MOVE.*#424242.*Todo -> Done' "$TMP/hosted.out" &&
  grep -q 'writer-lease guard: guard=verifier lease=\[writer=hosted epoch=2' "$TMP/hosted.out" &&
  grep -q 'mode=dry-run' "$TMP/hosted.out"; then
  pass 'hosted lease: --apply makes zero Project writes, drift report still emitted, header shows verifier + lease'
else
  fail "hosted lease (rc=$(cat "$TMP/hosted.rc"), writes=$(write_calls_of "$TMP/hosted.calls"); err: $(head -c 200 "$TMP/hosted.err"))"
fi

# ------------------------------------------- 2. laptop lease -> unchanged
printf '%s' '{"boardId":"devtoday-main","writer":"laptop","epoch":3,"heartbeatAt":"2026-12-03T00:00:00Z"}' \
  >"$TMP/lease-laptop.json"
PROJECT_RECONCILE_WRITER_LEASE_FILE="$TMP/lease-laptop.json" run_reconcile laptop
if [[ "$(cat "$TMP/laptop.rc")" == 0 ]] &&
  cmp -s "$TMP/base.calls" "$TMP/laptop.calls" &&
  cmp -s <(strip_volatile "$TMP/base.out") <(strip_volatile "$TMP/laptop.out") &&
  grep -q 'writer-lease guard: guard=apply lease=\[writer=laptop epoch=3' "$TMP/laptop.out"; then
  pass 'laptop lease: writes + report byte-for-byte the pre-guard behavior'
else
  fail "laptop lease (rc=$(cat "$TMP/laptop.rc"); calls diff: $(diff "$TMP/base.calls" "$TMP/laptop.calls" | head -3); out diff: $(diff <(strip_volatile "$TMP/base.out") <(strip_volatile "$TMP/laptop.out") | head -5))"
fi

# ------------------------------------------- 3a. malformed lease -> verifier
printf '%s' 'this is not json' >"$TMP/lease-bad.json"
PROJECT_RECONCILE_WRITER_LEASE_FILE="$TMP/lease-bad.json" run_reconcile bad
if [[ "$(write_calls_of "$TMP/bad.calls")" == 0 ]] &&
  grep -q 'guard=verifier lease=\[UNREADABLE/MALFORMED' "$TMP/bad.out"; then
  pass 'malformed lease: fails closed to verifier mode, zero writes'
else
  fail "malformed lease (writes=$(write_calls_of "$TMP/bad.calls"))"
fi

# ------------------------------------------- 3b. wrong-board lease -> verifier
printf '%s' '{"boardId":"some-other-board","writer":"laptop","epoch":1,"heartbeatAt":"2026-12-03T00:00:00Z"}' \
  >"$TMP/lease-wrongboard.json"
PROJECT_RECONCILE_WRITER_LEASE_FILE="$TMP/lease-wrongboard.json" run_reconcile wrongboard
if [[ "$(write_calls_of "$TMP/wrongboard.calls")" == 0 ]] &&
  grep -q 'guard=verifier lease=\[UNREADABLE/MALFORMED' "$TMP/wrongboard.out"; then
  pass 'lease for another board: fails closed to verifier mode, zero writes'
else
  fail "wrong-board lease (writes=$(write_calls_of "$TMP/wrongboard.calls"))"
fi

# ------------------------------------------- 3c. configured-but-missing lease file -> verifier
PROJECT_RECONCILE_WRITER_LEASE_FILE="$TMP/no-such-lease.json" run_reconcile missing
if [[ "$(write_calls_of "$TMP/missing.calls")" == 0 ]] &&
  grep -q 'guard=verifier lease=\[UNREADABLE/MALFORMED' "$TMP/missing.out"; then
  pass 'configured lease file missing: fails closed to verifier mode, zero writes'
else
  fail "missing configured lease file (writes=$(write_calls_of "$TMP/missing.calls"))"
fi

# ------------------------------------------- 4. default beside-script lease file
printf '%s' '{"boardId":"devtoday-main","writer":"hosted","epoch":5,"heartbeatAt":"2026-12-03T00:00:00Z"}' \
  >"$APP/writer-lease.json"
unset PROJECT_RECONCILE_WRITER_LEASE_FILE
run_reconcile beside
rm -f "$APP/writer-lease.json"
if [[ "$(write_calls_of "$TMP/beside.calls")" == 0 ]] &&
  grep -q 'guard=verifier lease=\[writer=hosted epoch=5' "$TMP/beside.out"; then
  pass 'default writer-lease.json beside the script is honored (hosted -> verifier)'
else
  fail "beside-script lease file (writes=$(write_calls_of "$TMP/beside.calls"))"
fi

# ------------------------------------------- 5. auto-add uses hosted sync
RECONCILE_TEST_ADD=1 run_reconcile autoadd
if [[ "$(cat "$TMP/autoadd.rc")" == 0 && "$(syncs_of "$TMP/autoadd.calls")" == 2 && "$(raw_project_writes_of "$TMP/autoadd.calls")" == 0 ]] &&
  grep -q -- '--add-issue developing-today/code#424243 --add-status Todo --set-field developing-today/code#424243=Kind=Task' "$TMP/autoadd.calls"; then
  pass 'auto-add sends membership, initial Status, and Kind in one hosted sync request'
else
  fail "auto-add (rc=$(cat "$TMP/autoadd.rc"), syncs=$(syncs_of "$TMP/autoadd.calls"), raw=$(raw_project_writes_of "$TMP/autoadd.calls"))"
fi

# Oracle: label-set membership, not the temporary epic-set filename, sets
# new-item Kind. Count add requests as well as checking their exact payloads.
RECONCILE_TEST_EPIC=only run_reconcile epic-only
if [[ "$(cat "$TMP/epic-only.rc")" == 0 && "$(grep -c -- '--add-issue' "$TMP/epic-only.calls")" == 1 ]] &&
  grep -q -- '--add-issue developing-today/code#424244 --add-status Todo --set-field developing-today/code#424244=Kind=Epic' "$TMP/epic-only.calls"; then
  pass 'epic-only discovery adds the new issue with Kind Epic'
else
  fail "epic-only discovery (rc=$(cat "$TMP/epic-only.rc"), calls=$(cat "$TMP/epic-only.calls"))"
fi
RECONCILE_TEST_ADD=1 RECONCILE_TEST_EPIC=only run_reconcile epic-mixed
if [[ "$(cat "$TMP/epic-mixed.rc")" == 0 && "$(grep -c -- '--add-issue' "$TMP/epic-mixed.calls")" == 2 ]] &&
  grep -q -- '--add-issue developing-today/code#424243 --add-status Todo --set-field developing-today/code#424243=Kind=Task' "$TMP/epic-mixed.calls" &&
  grep -q -- '--add-issue developing-today/code#424244 --add-status Todo --set-field developing-today/code#424244=Kind=Epic' "$TMP/epic-mixed.calls"; then
  pass 'mixed discovery keeps non-epic Kind Task and sets epic Kind Epic'
else
  fail "mixed discovery (rc=$(cat "$TMP/epic-mixed.rc"), calls=$(cat "$TMP/epic-mixed.calls"))"
fi
RECONCILE_TEST_ADD=1 RECONCILE_TEST_EPIC=overlap run_reconcile epic-overlap
if [[ "$(cat "$TMP/epic-overlap.rc")" == 0 && "$(grep -c -- '--add-issue' "$TMP/epic-overlap.calls")" == 1 ]] &&
  grep -q -- '--add-issue developing-today/code#424243 --add-status Todo --set-field developing-today/code#424243=Kind=Epic' "$TMP/epic-overlap.calls"; then
  pass 'overlapping now/epic discovery adds once with Kind Epic'
else
  fail "overlapping discovery (rc=$(cat "$TMP/epic-overlap.rc"), calls=$(cat "$TMP/epic-overlap.calls"))"
fi

# Oracle: convergence model — after a partial add, the next board snapshot
# contains membership but no Kind. A second pass repairs Kind without another
# add or a Todo reset, while an explicit Kind is never overwritten.
cp "$FIX/items.json" "$FIX/original-items.json"
for failure in kind lost; do
  cp "$FIX/original-items.json" "$FIX/items.json"
  RECONCILE_TEST_ADD=1 RECONCILE_TEST_PARTIAL="$failure" run_reconcile "partial-$failure"
  RECONCILE_TEST_ADD=1 run_reconcile "retry-$failure"
  if [[ "$(cat "$TMP/partial-$failure.rc")" != 0 && "$(cat "$TMP/retry-$failure.rc")" == 0 ]] &&
    grep -q -- '--set-item-field PVTI_NEW=Kind=Task' "$TMP/retry-$failure.calls" &&
    ! grep -q -- '--add-issue' "$TMP/retry-$failure.calls"; then
    pass "two-pass $failure failure: reports failure then repairs Kind without duplicate membership"
  else
    fail "two-pass $failure failure (first rc=$(cat "$TMP/partial-$failure.rc"), retry calls=$(cat "$TMP/retry-$failure.calls"))"
  fi
  PROJECT_RECONCILE_WRITER_LEASE_FILE="$TMP/lease-hosted.json" RECONCILE_TEST_ADD=1 run_reconcile "guard-$failure"
  if [[ "$(write_calls_of "$TMP/guard-$failure.calls")" == 0 ]]; then
    pass "two-pass $failure: hosted lease still prevents all writes"
  else
    fail "two-pass $failure: lease allowed writes"
  fi
  RECONCILE_TEST_ADD=1 run_reconcile "dry-$failure" --dry-run
  if [[ "$(write_calls_of "$TMP/dry-$failure.calls")" == 0 ]] && grep -q 'KIND-PROPOSE.*#424243' "$TMP/dry-$failure.out"; then
    pass "two-pass $failure: dry-run reports missing Kind without writing"
  else
    fail "two-pass $failure: dry-run wrote or omitted Kind proposal"
  fi
  jq '.data.organization.projectV2.items.nodes |= map(if .id == "PVTI_NEW" then . + {kindValue:{name:"Epic"}} else . end)' "$FIX/items.json" >"$FIX/items.tmp"
  mv "$FIX/items.tmp" "$FIX/items.json"
  RECONCILE_TEST_ADD=1 run_reconcile "explicit-$failure"
  if ! grep -q 'PVTI_NEW' "$TMP/explicit-$failure.calls"; then
    pass "two-pass $failure: preserves existing explicit Kind"
  else
    fail "two-pass $failure: overwrote explicit Kind"
  fi
done

echo
if [[ $FAILURES -gt 0 ]]; then
  echo "$FAILURES test(s) FAILED"
  exit 1
fi
echo "all tests passed"
