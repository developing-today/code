#!/usr/bin/env bash
# kaneo-cutover.test.sh — fixture tests for kaneo-cutover.sh (#6816).
#
# Oracle: pm-stack/STORE-MIGRATION-PLAN-6816.md §3-§4 plus
# doc/pm-stack/COLD-RESTORE-RUNBOOK.md step 1 — promotion may happen only
# when the old writer is fenced (proven by fence-check.sh) AND the final
# delta has landed (target table count and exact rows equal the source's).
# Rollback oracle: both the local source and promoted target writers must
# remain fenced through snapshot export; a failed post-export fence check
# must prevent pg_restore into the source.
# A refused promotion must not touch the stores at all.
#
# Every external binary is stubbed (pg_dump, pg_restore, psql on
# --pg-bin-dir; docker/systemctl via fence-check fixtures), so these
# checks verify the driver's ordering and gates, not a live database.
#
# Run from anywhere: bash pm-stack/scripts/kaneo-cutover.test.sh
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DRIVER="$SCRIPT_DIR/kaneo-cutover.sh"
BASH_BIN="${BASH:-$(command -v bash)}"

TMP_BASE="${TMPDIR:-/tmp/opencode}"
mkdir -p "$TMP_BASE"
TMP="$(mktemp -d "$TMP_BASE/kaneo-cutover.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT

FAILURES=0
pass() { printf 'ok - %s\n' "$1"; }
fail() {
  printf 'FAIL - %s\n' "$1"
  FAILURES=$((FAILURES + 1))
}

# --- stubs ---------------------------------------------------------------
mkdir -p "$TMP/bin" "$TMP/fx"
cat >"$TMP/bin/psql" <<'STUB'
#!/usr/bin/env bash
dsn=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    -d) dsn="$2"; shift 2 ;;
    *) shift ;;
  esac
done
printf 'psql\n' >>"$CUTOVER_FIXTURE_DIR/log"
case "$dsn" in
  *source*) f="$CUTOVER_FIXTURE_DIR/counts-source.txt" ;;
  *target*) f="$CUTOVER_FIXTURE_DIR/counts-target.txt" ;;
  *) echo "stub psql: unknown dsn" >&2; exit 1 ;;
esac
[ -r "$f" ] || { echo "stub psql: missing fixture $f" >&2; exit 1; }
cat "$f"
STUB
cat >"$TMP/bin/pg_dump" <<'STUB'
#!/usr/bin/env bash
dsn=""; out=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    -f) out="$2"; shift 2 ;;
    -d) dsn="$2"; shift 2 ;;
    *) shift ;;
  esac
done
[ -n "$out" ] || { echo "stub pg_dump: no -f" >&2; exit 1; }
case "$dsn" in
  *source*) role="source" ;;
  *target*) role="target" ;;
  *) echo "stub pg_dump: unknown dsn" >&2; exit 1 ;;
esac
printf 'pg_dump:%s\n' "$role" >>"$CUTOVER_FIXTURE_DIR/log"
printf 'dump\n' >"$out"
STUB
cat >"$TMP/bin/pg_restore" <<'STUB'
#!/usr/bin/env bash
dsn=""
clean=0
if_exists=0
exit_on_error=0
single_transaction=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --clean) clean=1; shift ;;
    --if-exists) if_exists=1; shift ;;
    --exit-on-error) exit_on_error=1; shift ;;
    --single-transaction) single_transaction=1; shift ;;
    -d) dsn="$2"; shift 2 ;;
    *) shift ;;
  esac
done
case "$dsn" in
  *source*) role="source" ;;
  *target*) role="target" ;;
  *) echo "stub pg_restore: unknown dsn" >&2; exit 1 ;;
esac
printf 'pg_restore:%s\n' "$role" >>"$CUTOVER_FIXTURE_DIR/log"
if [ "$role" = source ]; then
  printf 'single-transaction=%s clean=%s if-exists=%s exit-on-error=%s\n' "$single_transaction" "$clean" "$if_exists" "$exit_on_error" >"$CUTOVER_FIXTURE_DIR/restore-source-flags"
fi
STUB
chmod +x "$TMP/bin/psql" "$TMP/bin/pg_dump" "$TMP/bin/pg_restore"

printf 'postgresql://source-user:password@source-db:5432/kaneo\n' >"$TMP/source.dsn"
printf 'postgresql://target-user:password@target-db:5432/kaneo\n' >"$TMP/target.dsn"
python3 -I - "$TMP/backup.json" <<'PY'
import json, sys
from datetime import datetime, timezone, timedelta
finished = datetime.now(timezone.utc) - timedelta(minutes=5)
json.dump({
    "date": finished.date().isoformat(),
    "finishedAt": finished.isoformat(),
    "result": "complete",
    "archiveSha256": "a" * 64,
    "destinations": {"local": "ok", "r2": "ok", "drive": "ok"},
}, open(sys.argv[1], "w"))
PY
cp "$TMP/backup.json" "$TMP/kaneo-recovery.json"
python3 -I - "$TMP/kaneo-recovery.json" <<'PY'
import json, sys
with open(sys.argv[1]) as f: record = json.load(f)
record["source"] = {"host": "source-db", "port": 5432, "database": "kaneo"}
record["recoveryPointAt"] = record["finishedAt"]
with open(sys.argv[1], "w") as f: json.dump(record, f)
PY

# Fence fixtures: all writers stopped/inactive.
mkdir -p "$TMP/units"
printf 'inactive' >"$TMP/units/pm-kaneo.service"
printf 'inactive' >"$TMP/units/pm-kaneo.timer"
printf 'inactive' >"$TMP/units/docker-pm-grist.service"
printf 'inactive' >"$TMP/units/docker-pm-pad.service"
: >"$TMP/containers-clean.txt"
printf 'pm-stack-kaneo-1 running\n' >"$TMP/containers-kaneo-running.txt"

export CUTOVER_FIXTURE_DIR="$TMP/fx"
set_counts() { # $1 = source "tables rows", $2 = target "tables rows"
  printf '%s\n' "$1" >"$TMP/fx/counts-source.txt"
  printf '%s\n' "$2" >"$TMP/fx/counts-target.txt"
}
reset_log() { : >"$TMP/fx/log"; }
log_is_empty() { [ ! -s "$TMP/fx/log" ]; }

run() { "$BASH_BIN" "$DRIVER" "$@" 2>&1; }

common=(--pg-bin-dir "$TMP/bin" --source-dsn-file "$TMP/source.dsn" --target-dsn-file "$TMP/target.dsn" --target-home cluster-postgres --target-host target-db)
promote=(--backup-record-file "$TMP/backup.json" --kaneo-recovery-record-file "$TMP/kaneo-recovery.json")

# Rollback checks the promoted target separately from the local source writer.
cat >"$TMP/promoted-fence-check.sh" <<'STUB'
#!/usr/bin/env bash
host=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --target-host)
      [ "$#" -ge 2 ] && [ -n "$2" ] || exit 2
      host="$2"
      shift 2
      ;;
    *) exit 2 ;;
  esac
done
[ "$host" = 'target-db' ] || exit 2
echo 'FENCED: promoted target writer stopped'
STUB
chmod +x "$TMP/promoted-fence-check.sh"
promoted_fence=(--rollback-target-fence-check "$TMP/promoted-fence-check.sh")

# A directory is searchable/executable on Unix but is not a fence checker.
mkdir "$TMP/not-a-fence-checker"
status=0
out="$(run --mode rollback --dump-file "$TMP/not-a-checker.dump" --rollback-target-fence-check "$TMP/not-a-fence-checker" "${common[@]}")" || status=$?
if [ "$status" -eq 2 ] && [[ "$out" == *'not a regular executable file'* ]] && [[ "$out" != *'PREFLIGHT OK'* ]]; then
  pass 'rollback rejects a directory as the promoted-target fence checker before preflight'
else
  fail "rollback validates the target fence checker as a regular executable file before preflight (exit $status, output: $out)"
fi

# Rollback without an explicit promoted-target checker is a usage error before
# any helper or store command can run.
reset_log
status=0
out="$(run --mode rollback --dump-file "$TMP/no-target-fence.dump" "${common[@]}")" || status=$?
if [ "$status" -eq 2 ] && log_is_empty && [[ "$out" == *'--rollback-target-fence-check is required'* ]]; then
  pass 'rollback refuses to proceed without an explicit promoted-target fence checker'
else
  fail "rollback requires a promoted-target fence checker before any subprocess (exit $status, log: $(cat "$TMP/fx/log" | tr '\n' ' '), output: $out)"
fi

# 1. presync dumps then restores, and passes on schema parity.
set_counts '45 90139' '45 0'
reset_log
if out="$(run --mode presync --dump-file "$TMP/k.dump" --receipt "$TMP/r1.md" "${common[@]}")"; then
  if [ "$(cat "$TMP/fx/log" | tr '\n' ' ')" = "pg_dump:source pg_restore:target psql psql " ]; then
    pass 'presync dumps the source then restores into the target'
  else
    fail "presync dumps the source then restores into the target (log: $(cat "$TMP/fx/log" | tr '\n' ' '))"
  fi
  if grep -q 'PASS (schema)' "$TMP/r1.md" && ! grep -q 'target-db\|source-db' "$TMP/r1.md"; then
    pass 'presync receipt records schema parity and no DSN'
  else
    fail 'presync receipt records schema parity and no DSN'
  fi
else
  fail "presync passes on schema parity (exit $?, got: $out)"
fi

# 2. presync fails on a schema mismatch (fewer target tables).
set_counts '45 90139' '44 90000'
reset_log
if out="$(run --mode presync --dump-file "$TMP/k2.dump" --receipt "$TMP/r2.md" "${common[@]}")"; then
  fail "presync fails on schema mismatch (exit 0, got: $out)"
else
  if [ "$?" -eq 4 ] && grep -q 'FAIL — schema parity' "$TMP/r2.md"; then
    pass 'presync fails on schema mismatch with exit 4'
  else
    fail "presync fails on schema mismatch with exit 4 (got: $out)"
  fi
fi

# 3. promote refuses while a writer is running — and touches nothing.
set_counts '45 90139' '45 90139'
reset_log
if out="$(run --mode promote --receipt "$TMP/r3.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-kaneo-running.txt" "${promote[@]}" "${common[@]}")"; then
  fail "promote refuses while unfenced (exit 0, got: $out)"
else
  if [ "$?" -eq 3 ] && log_is_empty && grep -q 'REFUSED' "$TMP/r3.md"; then
    pass 'promote refuses unfenced, writes REFUSED, touches no store'
  else
    fail "promote refuses unfenced, writes REFUSED, touches no store (got: $out)"
  fi
fi

# 4. promote refuses on final-delta row mismatch even when fenced.
set_counts '45 90139' '45 89000'
reset_log
if out="$(run --mode promote --receipt "$TMP/r4.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" "${promote[@]}" "${common[@]}")"; then
  fail "promote fails on row mismatch (exit 0, got: $out)"
else
  if [ "$?" -eq 4 ] && grep -q 'FAIL — final-delta parity' "$TMP/r4.md"; then
    pass 'promote fails on row mismatch with exit 4'
  else
    fail "promote fails on row mismatch with exit 4 (got: $out)"
  fi
fi

# 5. promote passes when fenced and counts match; receipt carries the fence.
set_counts '45 90139' '45 90139'
reset_log
if out="$(run --mode promote --receipt "$TMP/r5.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" "${promote[@]}" "${common[@]}")"; then
  case "$out" in
  *'PROMOTE OK'*FENCED*) pass 'promote passes when fenced and parity holds' ;;
  *) fail "promote passes when fenced and parity holds (got: $out)" ;;
  esac
  if grep -q 'Fence: FENCED' "$TMP/r5.md" && grep -q '45 90139' "$TMP/r5.md" && grep -q 'RESTORE POINT OK' "$TMP/r5.md" && grep -q 'Kaneo recovery point OK' "$TMP/r5.md"; then
    pass 'promote receipt records the fence, backup restore point, and counts'
  else
    fail 'promote receipt records the fence, backup restore point, and counts'
  fi
else
  fail "promote passes when fenced and parity holds (exit $?, got: $out)"
fi

# 6. An unreadable target is a command failure (exit 5), not a pass.
set_counts '45 90139' '45 90139'
rm -f "$TMP/fx/counts-target.txt"
if out="$(run --mode promote --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" "${promote[@]}" "${common[@]}")"; then
  fail "unreadable target exits 5 (exit 0, got: $out)"
else
  [ "$?" -eq 5 ] && pass 'unreadable target exits 5' || fail "unreadable target exits 5 (got: $out)"
fi
printf '45 90139\n' >"$TMP/fx/counts-target.txt"

# 7. Promotion requires a fresh, complete, off-machine verified restore point.
python3 -I - "$TMP/backup.json" <<'PY'
import json, sys
with open(sys.argv[1]) as f: record = json.load(f)
record["destinations"]["r2"] = "failed"
with open(sys.argv[1], "w") as f: json.dump(record, f)
PY
reset_log
if out="$(run --mode promote --receipt "$TMP/r6.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" "${promote[@]}" "${common[@]}")"; then
  fail "promote refuses backup without verified R2 copy (exit 0, got: $out)"
else
  [ "$?" -eq 3 ] && log_is_empty && grep -q 'restore point' "$TMP/r6.md" && pass 'promote refuses incomplete backup before database access' || fail "promote refuses incomplete backup before database access (got: $out)"
fi
python3 -I - "$TMP/backup.json" <<'PY'
import json, sys
from datetime import datetime, timezone, timedelta
with open(sys.argv[1]) as f: record = json.load(f)
record["destinations"]["r2"] = "ok"
record["finishedAt"] = (datetime.now(timezone.utc) - timedelta(hours=37)).isoformat()
with open(sys.argv[1], "w") as f: json.dump(record, f)
PY
reset_log
if out="$(run --mode promote --receipt "$TMP/r7.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" "${promote[@]}" "${common[@]}")"; then
  fail "promote refuses stale backup (exit 0, got: $out)"
else
  [ "$?" -eq 3 ] && log_is_empty && grep -q 'restore point' "$TMP/r7.md" && pass 'promote refuses stale backup before database access' || fail "promote refuses stale backup before database access (got: $out)"
fi
python3 -I - "$TMP/backup.json" <<'PY'
import json, sys
from datetime import datetime, timezone, timedelta
with open(sys.argv[1]) as f: record = json.load(f)
record["finishedAt"] = (datetime.now(timezone.utc) - timedelta(minutes=5)).isoformat()
with open(sys.argv[1], "w") as f: json.dump(record, f)
PY

# Oracle: plan §2/§4 requires a verified Kaneo recovery point <=1 hour old,
# independently of the dashboard archive's configurable 36-hour bound.
# Mutate each evidence prerequisite; every refusal must precede PG access.
cp "$TMP/kaneo-recovery.json" "$TMP/kaneo-valid.json"
for mutation in stale future capture-after-finish wrong-host wrong-port wrong-db missing-time unverified malformed; do
  python3 -I - "$TMP/kaneo-valid.json" "$TMP/kaneo-recovery.json" "$mutation" <<'PY'
import json, sys
from datetime import datetime, timedelta, timezone
with open(sys.argv[1]) as f: record = json.load(f)
mutation = sys.argv[3]
if mutation == "stale": record["recoveryPointAt"] = (datetime.now(timezone.utc) - timedelta(hours=2)).isoformat()
if mutation == "future": record["recoveryPointAt"] = (datetime.now(timezone.utc) + timedelta(hours=1)).isoformat()
if mutation == "capture-after-finish": record["recoveryPointAt"] = datetime.now(timezone.utc).isoformat()
if mutation == "wrong-host": record["source"]["host"] = "other-db"
if mutation == "wrong-port": record["source"]["port"] = 5433
if mutation == "wrong-db": record["source"]["database"] = "other"
if mutation == "missing-time": del record["recoveryPointAt"]
if mutation == "unverified": record["destinations"]["drive"] = "failed"
with open(sys.argv[2], "w") as f:
    f.write("not json") if mutation == "malformed" else json.dump(record, f)
PY
  reset_log
  status=0
  out="$(run --mode promote --receipt "$TMP/rpo.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" --max-backup-age-hours 72 "${promote[@]}" "${common[@]}")" || status=$?
  if [ "$status" -eq 3 ] && log_is_empty && grep -q 'Kaneo recovery point' "$TMP/rpo.md"; then
    pass "promote refuses $mutation Kaneo recovery evidence before database access"
  else
    fail "promote refuses $mutation Kaneo recovery evidence (exit $status, got: $out)"
  fi
done
cp "$TMP/kaneo-valid.json" "$TMP/kaneo-recovery.json"
reset_log
status=0
out="$(run --mode promote --receipt "$TMP/missing-rpo.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" --backup-record-file "$TMP/backup.json" "${common[@]}")" || status=$?
if [ "$status" -eq 3 ] && log_is_empty && grep -q 'Kaneo recovery point' "$TMP/missing-rpo.md"; then
  pass 'promote refuses absent independent Kaneo recovery evidence'
else
  fail "promote refuses absent independent Kaneo recovery evidence (exit $status, got: $out)"
fi

# 8. rollback refuses while a writer is running — and touches nothing.
set_counts '45 90139' '45 90500'
reset_log
if out="$(run --mode rollback --dump-file "$TMP/k8.dump" --receipt "$TMP/r8.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-kaneo-running.txt" "${promoted_fence[@]}" "${common[@]}")"; then
  fail "rollback refuses while unfenced (exit 0, got: $out)"
else
  if [ "$?" -eq 3 ] && log_is_empty && grep -q 'REFUSED' "$TMP/r8.md"; then
    pass 'rollback refuses unfenced, writes REFUSED, touches no store'
  else
    fail "rollback refuses unfenced, writes REFUSED, touches no store (got: $out)"
  fi
fi

# 9. rollback replays target→source and passes on exact parity.
set_counts '45 90500' '45 90500'
rm -f "$TMP/fx/restore-source-flags"
reset_log
if out="$(run --mode rollback --dump-file "$TMP/k9.dump" --receipt "$TMP/r9.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" "${promoted_fence[@]}" "${common[@]}")"; then
  if [ "$(cat "$TMP/fx/log" | tr '\n' ' ')" = "pg_dump:target pg_restore:source psql psql " ]; then
    pass 'rollback dumps the target then replays into the source'
  else
    fail "rollback dumps the target then replays into the source (log: $(cat "$TMP/fx/log" | tr '\n' ' '))"
  fi
  if [ "$(cat "$TMP/fx/restore-source-flags")" = 'single-transaction=1 clean=1 if-exists=1 exit-on-error=1' ]; then
    pass 'rollback atomically replaces source objects from the target snapshot and stops on restore errors'
  else
    fail "rollback replaces source objects from the target snapshot (got: $(cat "$TMP/fx/restore-source-flags"))"
  fi
  case "$out" in
  *'ROLLBACK OK'*FENCED*) pass 'rollback passes when fenced and parity holds' ;;
  *) fail "rollback passes when fenced and parity holds (got: $out)" ;;
  esac
  if grep -q 'ROLLBACK OK' "$TMP/r9.md" && grep -q '45 90500' "$TMP/r9.md" && ! grep -q 'target-db\|source-db' "$TMP/r9.md"; then
    pass 'rollback receipt records the fence, the counts, and no DSN'
  else
    fail 'rollback receipt records the fence, the counts, and no DSN'
  fi
else
  fail "rollback passes when fenced and parity holds (exit $?, got: $out)"
fi

# 9b. rollback rechecks the local source writer after snapshot export and
# before replaying into the source.
cat >"$TMP/fence-changes-after-dump.sh" <<'STUB'
#!/usr/bin/env bash
calls_file="$CUTOVER_FIXTURE_DIR/fence-calls"
calls=0
[ ! -r "$calls_file" ] || calls="$(cat "$calls_file")"
calls=$((calls + 1))
printf '%s\n' "$calls" >"$calls_file"
if [ "$calls" -eq 1 ]; then
  echo 'FENCED: local source writer stopped before target snapshot'
else
  echo 'UNFENCED: local source writer active before source restore'
  exit 1
fi
STUB
chmod +x "$TMP/fence-changes-after-dump.sh"
set_counts '45 90500' '45 90500'
rm -f "$TMP/fx/fence-calls"
reset_log
status=0
out="$(run --mode rollback --dump-file "$TMP/k9b.dump" --receipt "$TMP/r9b.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" --fence-check "$TMP/fence-changes-after-dump.sh" "${promoted_fence[@]}" "${common[@]}")" || status=$?
if [ "$status" -eq 3 ] && [ "$(cat "$TMP/fx/log" | tr '\n' ' ')" = 'pg_dump:target ' ] && [ "$(cat "$TMP/fx/fence-calls")" -eq 2 ] && grep -q 'REFUSED' "$TMP/r9b.md"; then
  pass 'rollback refuses source replay when the local source writer is no longer fenced after snapshot export'
else
  fail "rollback rechecks the local source fence before replay (exit $status, log: $(cat "$TMP/fx/log" | tr '\n' ' '), output: $out)"
fi

# 9c. target fencing is rechecked after the snapshot and before source replay.
cat >"$TMP/promoted-fence-changes-after-dump.sh" <<'STUB'
#!/usr/bin/env bash
host=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --target-host)
      [ "$#" -ge 2 ] && [ -n "$2" ] || exit 2
      host="$2"
      shift 2
      ;;
    *) exit 2 ;;
  esac
done
[ "$host" = 'target-db' ] || exit 2
calls_file="$CUTOVER_FIXTURE_DIR/target-fence-calls"
calls=0
[ ! -r "$calls_file" ] || calls="$(cat "$calls_file")"
calls=$((calls + 1))
printf '%s\n' "$calls" >"$calls_file"
if [ "$calls" -eq 1 ]; then
  echo 'FENCED: promoted target writer stopped before snapshot'
else
  echo 'UNFENCED: promoted target writer active before source restore'
  exit 1
fi
STUB
chmod +x "$TMP/promoted-fence-changes-after-dump.sh"
set_counts '45 90500' '45 90500'
rm -f "$TMP/fx/target-fence-calls"
reset_log
status=0
out="$(run --mode rollback --dump-file "$TMP/k9c.dump" --receipt "$TMP/r9c.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" --rollback-target-fence-check "$TMP/promoted-fence-changes-after-dump.sh" "${common[@]}")" || status=$?
if [ "$status" -eq 3 ] && [ "$(cat "$TMP/fx/log" | tr '\n' ' ')" = 'pg_dump:target ' ] && [ "$(cat "$TMP/fx/target-fence-calls")" -eq 2 ] && grep -q 'REFUSED' "$TMP/r9c.md"; then
  pass 'rollback refuses source replay when the promoted target is no longer fenced after snapshot export'
else
  fail "rollback rechecks promoted target fence before source replay (exit $status, log: $(cat "$TMP/fx/log" | tr '\n' ' '), output: $out)"
fi

# 9d. the local source fence is checked last, because the target checker may
# take long enough for the local manager to restart while that check runs.
cat >"$TMP/source-fence-after-target-recheck.sh" <<'STUB'
#!/usr/bin/env bash
while [ "$#" -gt 0 ]; do
  case "$1" in
    --units-dir | --containers-file)
      [ "$#" -ge 2 ] && [ -n "$2" ] || exit 2
      shift 2
      ;;
    *) exit 2 ;;
  esac
done
calls_file="$CUTOVER_FIXTURE_DIR/source-fence-calls"
calls=0
[ ! -r "$calls_file" ] || calls="$(cat "$calls_file")"
calls=$((calls + 1))
printf '%s\n' "$calls" >"$calls_file"
if [ "$calls" -eq 2 ] && [ -e "$CUTOVER_FIXTURE_DIR/target-recheck-complete" ]; then
  echo 'UNFENCED: local source writer restarted during target recheck'
  exit 1
fi
echo 'FENCED: local source writer stopped'
STUB
cat >"$TMP/promoted-fence-completes-last.sh" <<'STUB'
#!/usr/bin/env bash
[ "$#" -eq 2 ] && [ "$1" = '--target-host' ] && [ "$2" = 'target-db' ] || exit 2
calls_file="$CUTOVER_FIXTURE_DIR/target-last-fence-calls"
calls=0
[ ! -r "$calls_file" ] || calls="$(cat "$calls_file")"
calls=$((calls + 1))
printf '%s\n' "$calls" >"$calls_file"
if [ "$calls" -eq 2 ]; then
  : >"$CUTOVER_FIXTURE_DIR/target-recheck-complete"
fi
echo 'FENCED: promoted target writer stopped'
STUB
chmod +x "$TMP/source-fence-after-target-recheck.sh" "$TMP/promoted-fence-completes-last.sh"
set_counts '45 90500' '45 90500'
rm -f "$TMP/fx/source-fence-calls" "$TMP/fx/target-last-fence-calls" "$TMP/fx/target-recheck-complete"
reset_log
status=0
out="$(run --mode rollback --dump-file "$TMP/k9d.dump" --receipt "$TMP/r9d.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" --fence-check "$TMP/source-fence-after-target-recheck.sh" --rollback-target-fence-check "$TMP/promoted-fence-completes-last.sh" "${common[@]}")" || status=$?
if [ "$status" -eq 3 ] && [ "$(cat "$TMP/fx/log" | tr '\n' ' ')" = 'pg_dump:target ' ] && [ "$(cat "$TMP/fx/source-fence-calls")" -eq 2 ] && [ "$(cat "$TMP/fx/target-last-fence-calls")" -eq 2 ] && grep -q 'REFUSED' "$TMP/r9d.md"; then
  pass 'rollback checks the local source fence after the promoted-target recheck before source replay'
else
  fail "rollback leaves the local source fence as the last check before replay (exit $status, log: $(cat "$TMP/fx/log" | tr '\n' ' '), output: $out)"
fi

# 10. rollback fails when the replayed source still disagrees with the target.
set_counts '45 90400' '45 90500'
reset_log
if out="$(run --mode rollback --dump-file "$TMP/k10.dump" --receipt "$TMP/r10.md" --units-dir "$TMP/units" --containers-file "$TMP/containers-clean.txt" "${promoted_fence[@]}" "${common[@]}")"; then
  fail "rollback fails on replay mismatch (exit 0, got: $out)"
else
  if [ "$?" -eq 4 ] && grep -q 'FAIL — replay parity' "$TMP/r10.md"; then
    pass 'rollback fails on replay mismatch with exit 4'
  else
    fail "rollback fails on replay mismatch with exit 4 (got: $out)"
  fi
fi

# 11. rollback rejects --unreachable: the writer being fenced is local.
reset_log
if run --mode rollback --unreachable --dump-file "$TMP/k11.dump" "${promoted_fence[@]}" "${common[@]}" >/dev/null 2>&1; then
  fail 'rollback --unreachable exits 2'
else
  [ "$?" -eq 2 ] && log_is_empty && pass 'rollback --unreachable exits 2 with no subprocess' || fail 'rollback --unreachable exits 2 with no subprocess'
fi

# 12. Contract (#3352): usage errors before any subprocess (exit 2).
reset_log
if run --bogus >/dev/null 2>&1; then fail 'unknown flag exits 2'; else
  [ "$?" -eq 2 ] && pass 'unknown flag exits 2' || fail 'unknown flag exits 2'
fi
if run "${common[@]}" >/dev/null 2>&1; then fail 'missing --mode exits 2'; else
  [ "$?" -eq 2 ] && pass 'missing --mode exits 2' || fail 'missing --mode exits 2'
fi
if run --mode presync --source-dsn-file "$TMP/source.dsn" --target-dsn-file "$TMP/target.dsn" >/dev/null 2>&1; then
  fail 'missing --dump-file for presync exits 2'
else
  [ "$?" -eq 2 ] && pass 'missing --dump-file for presync exits 2' || fail 'missing --dump-file for presync exits 2'
fi
if run --mode promote --source-dsn-file "$TMP/source.dsn" --target-dsn-file "$TMP/target.dsn" >/dev/null 2>&1; then
  fail 'missing backup record exits 2'
else
  [ "$?" -eq 2 ] && pass 'missing backup record exits 2' || fail 'missing backup record exits 2'
fi
if run --mode rollback --source-dsn-file "$TMP/source.dsn" --target-dsn-file "$TMP/target.dsn" >/dev/null 2>&1; then
  fail 'missing --dump-file for rollback exits 2'
else
  [ "$?" -eq 2 ] && pass 'missing --dump-file for rollback exits 2' || fail 'missing --dump-file for rollback exits 2'
fi
if run --mode promote --source-dsn-file "$TMP/nope.dsn" --target-dsn-file "$TMP/target.dsn" >/dev/null 2>&1; then
  fail 'unreadable source DSN exits 2'
else
  [ "$?" -eq 2 ] && pass 'unreadable source DSN exits 2' || fail 'unreadable source DSN exits 2'
fi
log_is_empty && pass 'usage errors ran no subprocess' || fail 'usage errors ran no subprocess'

# Oracle (#6816): target identity rejection in EVERY mode happens before any
# PG/fence process or dump/receipt write. Valid offline preflight does too.
cat >"$TMP/bin/fence-spy" <<'STUB'
#!/usr/bin/env bash
printf 'fence\n' >>"$CUTOVER_FIXTURE_DIR/log"
echo 'FENCED: fixture'
STUB
chmod +x "$TMP/bin/fence-spy"
safe=(--pg-bin-dir "$TMP/bin" --source-dsn-file "$TMP/source.dsn" --target-dsn-file "$TMP/target.dsn" --fence-check "$TMP/bin/fence-spy" --rollback-target-fence-check "$TMP/promoted-fence-check.sh" --dump-file "$TMP/safety.dump" --receipt "$TMP/safety.md" --backup-record-file "$TMP/backup.json")
reject_identity() {
  local label="$1" mode status
  shift
  for mode in preflight presync promote rollback; do
    reset_log
    args=(--target-home cluster-postgres --target-host target-db)
    [ "$#" -eq 0 ] || args=("$@")
    status=0
    run --mode "$mode" "${safe[@]}" "${args[@]}" >"$TMP/out" 2>&1 || status=$?
    if [ "$status" -eq 2 ] && log_is_empty && [ ! -e "$TMP/safety.dump" ] && [ ! -e "$TMP/safety.md" ]; then
      pass "$mode rejects $label without effects"
    else
      fail "$mode rejects $label without effects (exit $status: $(cat "$TMP/out"))"
    fi
    rm -f "$TMP/safety.dump" "$TMP/safety.md"
  done
}
for syntax in split equals; do
  reset_log
  identity=(--target-home cluster-postgres --target-host target-db)
  [ "$syntax" = split ] || identity=(--target-home=cluster-postgres --target-host=target-db)
  if run --mode preflight --source-dsn-file "$TMP/source.dsn" --target-dsn-file "$TMP/target.dsn" "${identity[@]}" --fence-check "$TMP/absent" --dump-file "$TMP/safety.dump" --receipt "$TMP/safety.md" >"$TMP/out" 2>&1 && log_is_empty && [ ! -e "$TMP/safety.dump" ] && [ ! -e "$TMP/safety.md" ] && grep -q 'PREFLIGHT OK' "$TMP/out"; then
    pass "offline preflight ($syntax) needs no backup/fence and has no effects"
  else
    fail "offline preflight ($syntax) (got: $(cat "$TMP/out"))"
  fi
done
reject_identity 'missing identity' --target-home cluster-postgres --target-host other-db
reject_identity 'wrong home' --target-home supabase --target-host target-db
reject_identity 'mismatched host' --target-home cluster-postgres --target-host other-db
reject_identity 'empty host' --target-home=cluster-postgres --target-host=
for dsn in \
  'postgresql://target@db.SuPaBaSe.Co/kaneo' \
  'postgresql://target@db.%73upabase.com/kaneo' \
  'postgresql://target@db.supabase.co./kaneo' \
  'postgresql://target@MUSE-%64EV2/kaneo' \
  'postgresql://target@target-db/muse-%64ev2' \
  'postgresql://muse-dev2:pw@target-db/kaneo' \
  'host=target-db dbname=kaneo' \
  'postgresql://target@target-db/kaneo?host=other' \
  'postgresql://target@target-db/kaneo?%68ostaddr=1.2.3.4' \
  'postgresql://target@target-db/kaneo?service=retired' \
  'postgresql://target@target-db,other/kaneo' \
  'postgresql://target@%2Ftmp/kaneo' \
  'postgresql:///kaneo' \
  'postgresql://target@target-db/' \
  'postgresql://target@target-db/kaneo#ignored' \
  'postgresql://target@target-db:bad/kaneo' \
  'postgresql://target@target-db/kaneo?dbname=other' \
  'postgresql://target@target-db/kaneo?options=-c%20search_path=public' \
  'postgresql://target@target-db/kaneo?sslmode=require&sslmode=disable'; do
  printf '%s\n' "$dsn" >"$TMP/target.dsn"
  reject_identity 'forbidden/ambiguous URI' --target-home cluster-postgres --target-host target-db
done
printf 'postgresql://source@SOURCE-db:5432/kan%%65o\n' >"$TMP/source.dsn"
printf 'postgres://different:credentials@source-db/kaneo\n' >"$TMP/target.dsn"
reject_identity 'same database with different credentials' --target-home cluster-postgres --target-host source-db
printf 'postgresql://source@source-db/kaneo?host=other\n' >"$TMP/source.dsn"
printf 'postgresql://target@target-db/kaneo\n' >"$TMP/target.dsn"
reject_identity 'ambiguous source' --target-home cluster-postgres --target-host target-db

if ((FAILURES)); then
  printf 'kaneo-cutover.test.sh: %d check(s) failed\n' "$FAILURES"
  exit 1
fi
echo 'LIMITATION: stubbed pg_dump/pg_restore/psql and fixture fence state; these checks verify the gated sequence, not a live cutover.'
echo 'kaneo-cutover.test.sh: all checks passed'
