#!/usr/bin/env bash
# Verify the export wrappers' run record (code#16990): every real
# run leaves one JSON record the laptop-backups watchdog reads.
# Oracle: for each wrapper (run-export.sh, run-export-d1.sh), a run
# that fails before the export (bws missing, or `bws secret list`
# failing) exits non-zero AND leaves a record with result=failed,
# failing_step=credentials, the run's exit code, and the wrapper's
# own job name; a usage-rejected invocation exits 2 and leaves NO
# record (a rejected run is not a run, mirroring
# pm-dashboard-backup). The success path shares the same single
# writer with the result derived from the exit code; it is not
# exercised here because it needs live Bitwarden + Cloudflare (+
# Turso) access, and the watchdog suite
# (nixos/home/laptop-backups-watchdog.test.sh) covers the reader
# contract for complete records.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/home" "$tmp/bin"
record="$tmp/fleet-queue/.last-run.json"

check_record_failed() { # $1 wrapper tag, $2 expected job name
  python3 - "$record" "$2" <<'PYEOF'
import json, sys
rec = json.load(open(sys.argv[1]))
assert rec["job"] == sys.argv[2], rec
assert rec["result"] == "failed", rec
assert rec["failing_step"] == "credentials", rec
assert rec["exit_code"] == 1, rec
assert rec["started_at"] and rec["finished_at"], rec
PYEOF
  echo "ok: $1: failed run record written"
}

run_wrapper() { # $1 script path; sets $status
  set +e
  HOME="$tmp/home" FLEET_QUEUE_BACKUP_RECORD="$record" PATH="$tmp/bin:/usr/bin:/bin" \
    bash "$1" >"$tmp/out" 2>&1
  status=$?
  set -e
}

for spec in "run-export.sh fleet-queue-backup-export" "run-export-d1.sh fleet-queue-backup-export-d1"; do
  set -- $spec
  script="$here/$1"
  job="$2"

  # bws missing entirely -> exit 1, failed record
  rm -f "$record" "$tmp/bin/bws"
  run_wrapper "$script"
  if [[ $status -ne 1 ]]; then
    printf 'FAIL: %s bws-missing run exited %s, want 1\n' "$1" "$status" >&2
    exit 1
  fi
  check_record_failed "$1 bws-missing" "$job"

  # bws present but `bws secret list` fails -> exit 1, failed record
  rm -f "$record"
  printf '#!/usr/bin/env bash\nexit 1\n' >"$tmp/bin/bws"
  chmod +x "$tmp/bin/bws"
  run_wrapper "$script"
  if [[ $status -ne 1 ]]; then
    printf 'FAIL: %s bws-failing run exited %s, want 1\n' "$1" "$status" >&2
    exit 1
  fi
  check_record_failed "$1 bws-failing" "$job"

  # usage rejection -> exit 2 and NO record
  rm -f "$record"
  set +e
  HOME="$tmp/home" FLEET_QUEUE_BACKUP_RECORD="$record" PATH="$tmp/bin:/usr/bin:/bin" \
    bash "$script" --unexpected >"$tmp/out" 2>&1
  status=$?
  set -e
  if [[ $status -ne 2 ]]; then
    printf 'FAIL: %s usage rejection exited %s, want 2\n' "$1" "$status" >&2
    exit 1
  fi
  if [[ -e $record ]]; then
    printf 'FAIL: %s usage-rejected run left a record at %s\n' "$1" "$record" >&2
    exit 1
  fi
  echo "ok: $1 usage-rejected: no record"
done

echo 'test-export-run-record.sh: all checks passed'
