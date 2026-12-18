#!/usr/bin/env bash
# Load the D1 backup-home credentials at runtime, then run the
# repo-owned D1 -> Turso home export (mesh class D, #13458).
# Credentials are fetched from Bitwarden by secret name and exposed
# only to this process tree; nothing is persisted in systemd unit
# files. The home's token (turso.d1-backup-fleet-queue-backup-rw-token)
# is minted when the home database is provisioned; until that vault
# entry exists this wrapper fails with a clear message and the timer
# stays visibly unprovisioned rather than half-working.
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
  printf 'run-d1-home-export.sh: cannot resolve script path\n' >&2
  exit 1
fi
FQ_DIR="$(cd "$(dirname "$script_path")/.." && pwd -P)"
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
TURSO_HOME_TOKEN="$(secret turso.d1-backup-fleet-queue-backup-rw-token)"
[[ -n $CLOUDFLARE_API_TOKEN && -n $TURSO_HOME_TOKEN ]] || {
  echo "fleet-queue-backup: credentials incomplete in Bitwarden (need cloudflare.api-token-account-wide and turso.d1-backup-fleet-queue-backup-rw-token)" >&2
  exit 1
}
export CLOUDFLARE_API_TOKEN TURSO_HOME_TOKEN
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
exec /usr/bin/env python3 "$FQ_DIR/bin/export_to_turso.py"
