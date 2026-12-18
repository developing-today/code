#!/usr/bin/env bash
# Load the fleet-queue backup credentials at runtime, then run the
# repo-owned D1 -> D1 export (CF-3, #14943): the live D1 `fleet-queue`
# plane into the backup D1 `fleet-queue-backup`. This is the successor
# of run-export.sh (the Turso -> D1 leg); it takes over the daily
# schedule when CF-2's cutover is verified and the D1 units are
# installed (see docs/RUNBOOK.md, CF-3 activation). Credentials are
# fetched from Bitwarden by secret name and exposed only to this
# process tree; nothing is persisted in systemd unit files.
# Command line: no arguments.
if [[ $# -ne 0 ]]; then
  printf 'Unknown argument: %q\n' "$1" >&2
  printf 'Usage: %s\n' "$0" >&2
  exit 2
fi
set -euo pipefail
# Anchor on the resolved script path (#24250): invoking through a
# symlink must use the real tree, never the symlink's decoy tree.
script_path="$(readlink -f -- "$0" 2>/dev/null)" || script_path=""
if [[ -z "$script_path" ]]; then
  printf 'run-export-d1.sh: cannot resolve script path\n' >&2
  exit 1
fi
FQ_DIR="$(cd "$(dirname "$script_path")/.." && pwd -P)"
# --- run record (code#16990) -------------------------------------------------
# Every real run (complete or failed) leaves one JSON record at
# $FQ_RECORD: the artefact the laptop-backups watchdog's fleet-queue
# job reads to name a stopped, failing, or silently stale export.
# The EXIT trap below is the only writer, following the
# pm-dashboard-backup pattern: FQ_STEP names the phase in progress,
# a failed record carries result=failed + failing_step, and the
# record is written atomically (tmp + replace) beside no dated dir,
# so no prune can remove it. A usage-rejected run (above) is not a
# run and leaves no record. This is the live leg's wrapper, so its
# record is the one the watchdog reads today; run-export.sh (the
# retired Turso leg) writes the same path for the day its leg is
# restored — only one leg is ever enabled at a time
# (install-units.sh). FLEET_QUEUE_BACKUP_RECORD overrides the path
# for tests.
FQ_RECORD="${FLEET_QUEUE_BACKUP_RECORD:-$HOME/backups/fleet-queue/.last-run.json}"
FQ_STARTED_AT="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
FQ_STEP="credentials"
write_fq_record() {
  local rc="$1" result="failed"
  [[ $rc -eq 0 ]] && result="complete"
  FQ_RECORD="$FQ_RECORD" FQ_STARTED_AT="$FQ_STARTED_AT" FQ_STEP="$FQ_STEP" \
    FQ_RESULT="$result" FQ_EXIT_CODE="$rc" python3 - <<'PYEOF' || true
import json, os, tempfile
from datetime import datetime, timezone
rec = {
    "job": "fleet-queue-backup-export-d1",
    "started_at": os.environ["FQ_STARTED_AT"],
    "finished_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "result": os.environ["FQ_RESULT"],
    "exit_code": int(os.environ["FQ_EXIT_CODE"]),
    "failing_step": None if os.environ["FQ_RESULT"] == "complete" else os.environ["FQ_STEP"],
}
path = os.environ["FQ_RECORD"]
os.makedirs(os.path.dirname(path), exist_ok=True)
fd, tmp = tempfile.mkstemp(dir=os.path.dirname(path), prefix=".last-run.", suffix=".tmp")
with os.fdopen(fd, "w") as fh:
    json.dump(rec, fh, indent=2)
    fh.write("\n")
os.replace(tmp, path)
PYEOF
}
FQ_INTERRUPTED=""
on_exit() {
  local rc=$?
  # A trapped signal forces a failed record even when bash enters
  # this handler with $? still 0 (waiting on a child in the same
  # process group: the child takes the signal, bash reads clean).
  if [[ -n $FQ_INTERRUPTED && $rc -eq 0 ]]; then rc=$((128 + FQ_INTERRUPTED)); fi
  write_fq_record "$rc"
}
on_signal() {
  FQ_INTERRUPTED="$1"
  exit $((128 + $1))
}
trap on_exit EXIT
trap 'on_signal 1' HUP
trap 'on_signal 2' INT
trap 'on_signal 15' TERM
if [[ -z ${BWS_ACCESS_TOKEN-} && -f ~/.config/bitwarden/access-token ]]; then
  BWS_ACCESS_TOKEN="$(cat ~/.config/bitwarden/access-token)"
  export BWS_ACCESS_TOKEN
fi
if ! command -v bws >/dev/null 2>&1 && [[ -x "$HOME/tools/bin/bws" ]]; then
  export PATH="$HOME/tools/bin:$PATH"
fi
command -v bws >/dev/null 2>&1 || {
  echo "fleet-queue-backup: bws not found" >&2
  exit 1
}
secrets="$(bws secret list 2>/dev/null)" || {
  echo "fleet-queue-backup: bws secret list failed" >&2
  exit 1
}
secret() {
  printf '%s' "$secrets" | python3 -c 'import json,sys
key=sys.argv[1]
for item in json.load(sys.stdin):
    if item.get("key") == key:
        print(item.get("value", "")); break' "$1"
}
CLOUDFLARE_API_TOKEN="$(secret cloudflare.api-token-account-wide)"
[[ -n $CLOUDFLARE_API_TOKEN ]] || {
  echo "fleet-queue-backup: credentials incomplete in Bitwarden (need cloudflare.api-token-account-wide)" >&2
  exit 1
}
export CLOUDFLARE_API_TOKEN
FQ_STEP="account-discovery"
# The account id is configuration, not a credential: discover the one
# account the token can see rather than storing a second copy of it.
CLOUDFLARE_ACCOUNT_ID="$(python3 -c '
import json, os, urllib.request
req = urllib.request.Request("https://api.cloudflare.com/client/v4/accounts")
req.add_header("Authorization", "Bearer " + os.environ["CLOUDFLARE_API_TOKEN"])
with urllib.request.urlopen(req, timeout=60) as resp:
    accounts = json.load(resp)["result"]
assert len(accounts) == 1, f"expected exactly one account, found {len(accounts)}"
print(accounts[0]["id"])')"
export CLOUDFLARE_ACCOUNT_ID
FQ_STEP="export"
# Not exec: the EXIT trap above must survive to write the run record,
# so the export runs as a child and its exit code becomes this
# script's (and the record's).
/usr/bin/env python3 "$FQ_DIR/bin/export_d1_to_d1.py"
