#!/usr/bin/env bash
# Load the fleet-queue backup credentials at runtime, then run the
# repo-owned Turso -> D1 export. Credentials are fetched from
# Bitwarden by secret name and exposed only to this process tree;
# nothing is persisted in systemd unit files.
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
  printf 'run-export.sh: cannot resolve script path\n' >&2
  exit 1
fi
FQ_DIR="$(cd "$(dirname "$script_path")/.." && pwd -P)"
# --- run record (code#16990) -------------------------------------------------
# Every run of the export proper (complete or failed) leaves one JSON
# record at $FQ_RECORD, following pm-dashboard-backup's .last-run.json
# pattern: it is the artefact the laptop-backups watchdog reads to
# name a stopped or silently stale export. The usage-error exit above
# precedes the trap, so a mistyped manual invocation writes no record.
# One EXIT trap only (bash traps replace, not stack), installed here
# so every later exit path is recorded: credential failures, the
# account-discovery failure, and the export itself. The export below
# therefore runs WITHOUT exec: exec would replace this shell and the
# trap would never fire.
FQ_RECORD="${FLEET_QUEUE_BACKUP_RECORD:-$HOME/backups/fleet-queue/.last-run.json}"
FQ_STARTED_AT="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
FQ_STEP="credentials"
fq_write_record() {
  local rc=$?
  local result="failed"
  [ "$rc" -eq 0 ] && result="complete"
  mkdir -p "$(dirname "$FQ_RECORD")" 2>/dev/null || return 0
  FQ_RECORD="$FQ_RECORD" FQ_STARTED_AT="$FQ_STARTED_AT" FQ_STEP="$FQ_STEP" \
    FQ_RESULT="$result" FQ_RC="$rc" python3 - <<'PYEOF' 2>/dev/null || true
import json, os
from datetime import datetime, timezone
rec = {
    "job": "fleet-queue-backup-export",
    "started_at": os.environ["FQ_STARTED_AT"],
    "finished_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "result": os.environ["FQ_RESULT"],
    "exit_code": int(os.environ["FQ_RC"]),
    "failing_step": None if os.environ["FQ_RESULT"] == "complete" else os.environ["FQ_STEP"],
}
tmp = os.environ["FQ_RECORD"] + ".tmp"
with open(tmp, "w") as fh:
    json.dump(rec, fh)
os.replace(tmp, os.environ["FQ_RECORD"])
PYEOF
}
trap fq_write_record EXIT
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
TURSO_QUEUE_TOKEN="$(secret turso.fleet-queue-rw-token)"
CLOUDFLARE_API_TOKEN="$(secret cloudflare.api-token-account-wide)"
[[ -n $TURSO_QUEUE_TOKEN && -n $CLOUDFLARE_API_TOKEN ]] || {
  echo "fleet-queue-backup: credentials incomplete in Bitwarden" >&2
  exit 1
}
export TURSO_QUEUE_TOKEN CLOUDFLARE_API_TOKEN
# The account id is configuration, not a credential: discover the one
# account the token can see rather than storing a second copy of it.
FQ_STEP="account-discovery"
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
/usr/bin/env python3 "$FQ_DIR/bin/export_to_d1.py"
