#!/usr/bin/env bash
# Load the dedicated-backup-account Drive grant from Bitwarden, mint a
# short-lived access token, then run the repo-owned all-mirror Drive
# uploader. Never persist credentials in systemd unit files.
# Command line: no arguments.
if [[ $# -ne 0 ]]; then
  printf 'Unknown argument: %q\n' "$1" >&2
  printf 'Usage: %s\n' "$0" >&2
  exit 2
fi
set -euo pipefail
GB_DIR="$(cd "$(dirname "$0")/.." && pwd)"
# Match run-r2.sh: fetch secrets at runtime by key name and expose them
# only to this process tree via rclone's environment-based remote config.
# bws authenticates from the user session (or BWS_ACCESS_TOKEN when set);
# no credential is embedded in this file.
if ! command -v bws >/dev/null 2>&1 && [[ -x "$HOME/tools/bin/bws" ]]; then
  export PATH="$HOME/tools/bin:$PATH"
fi
command -v bws >/dev/null 2>&1 || {
  echo "github-backup-drive: bws not found" >&2
  exit 1
}
if ! command -v rclone >/dev/null 2>&1; then
  rclone_bin="$(ls -d /nix/store/*-rclone-[0-9]*/bin/rclone 2>/dev/null | sort -V | tail -1)"
  [[ -n $rclone_bin && -x $rclone_bin ]] || {
    echo "github-backup-drive: rclone not found in PATH or nix store" >&2
    exit 1
  }
  export PATH="$(dirname "$rclone_bin"):$PATH"
fi
secrets="$(bws secret list 2>/dev/null)" || {
  echo "github-backup-drive: bws secret list failed" >&2
  exit 1
}
secret() {
  printf '%s' "$secrets" | python3 -c 'import json,sys
key=sys.argv[1]
for item in json.load(sys.stdin):
    if item.get("key") == key:
        print(item.get("value", "")); break' "$1"
}
client_id="$(secret google.cold-store-reaper.client-id)"
client_secret="$(secret google.cold-store-reaper.client-secret)"
refresh_token="$(secret google.backup-0x111dev.refresh-token)"
[[ -n $client_id && -n $client_secret && -n $refresh_token ]] || {
  echo "github-backup-drive: Drive grant incomplete in Bitwarden" >&2
  exit 1
}
# rclone's Drive backend only refreshes a token whose JSON carries a live
# access token; mint one now (the stored refresh token does the rest on
# later runs, when rclone rewrites its own token file — under env config
# the token is fixed for this process, so the mint happens every run).
access_token="$(curl -s --max-time 30 -X POST \
  -d "client_id=$client_id&client_secret=$client_secret&refresh_token=$refresh_token&grant_type=refresh_token" \
  https://oauth2.googleapis.com/token |
  python3 -c 'import json,sys; print(json.load(sys.stdin)["access_token"])')"
[[ -n $access_token ]] || {
  echo "github-backup-drive: Drive token exchange failed" >&2
  exit 1
}
expiry="$(date -u -d '+3500 seconds' +%Y-%m-%dT%H:%M:%SZ)"
token_json="$(
  python3 - "$access_token" "$refresh_token" "$expiry" <<'PYEOF'
import json, sys
print(json.dumps({
    "access_token": sys.argv[1],
    "token_type": "Bearer",
    "refresh_token": sys.argv[2],
    "expiry": sys.argv[3],
}))
PYEOF
)"
export RCLONE_CONFIG_GDRIVE_TYPE=drive
export RCLONE_CONFIG_GDRIVE_CLIENT_ID="$client_id"
export RCLONE_CONFIG_GDRIVE_CLIENT_SECRET="$client_secret"
export RCLONE_CONFIG_GDRIVE_SCOPE=drive
export RCLONE_CONFIG_GDRIVE_TOKEN="$token_json"
exec /usr/bin/env python3 "$GB_DIR/bin/bundle_drive_all.py"
