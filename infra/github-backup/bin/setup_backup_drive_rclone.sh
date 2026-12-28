#!/usr/bin/env bash
# Source in an Actions step with the existing private backup Drive credentials.
# Do not enable xtrace. Tokens stay in this step's environment.
backup_drive_token="$(
  curl -fsS --max-time 30 -X POST \
    --data-urlencode "client_id=$BACKUP_DRIVE_CLIENT_ID" \
    --data-urlencode "client_secret=$BACKUP_DRIVE_CLIENT_SECRET" \
    --data-urlencode "refresh_token=$BACKUP_DRIVE_REFRESH_TOKEN" \
    --data-urlencode grant_type=refresh_token https://oauth2.googleapis.com/token |
    python3 -c 'import json,sys; print(json.load(sys.stdin)["access_token"])'
)"
if [[ -z $backup_drive_token ]]; then
  printf 'Backup Drive authentication failed.\n' >&2
  return 1
fi
printf '::add-mask::%s\n' "$backup_drive_token"
export RCLONE_CONFIG_GDRIVE_TYPE=drive
export RCLONE_CONFIG_GDRIVE_SCOPE=drive
export RCLONE_CONFIG_GDRIVE_CLIENT_ID="$BACKUP_DRIVE_CLIENT_ID"
export RCLONE_CONFIG_GDRIVE_CLIENT_SECRET="$BACKUP_DRIVE_CLIENT_SECRET"
export RCLONE_CONFIG_GDRIVE_TOKEN="$(
  python3 -c 'import json,os,sys; print(json.dumps(dict(access_token=sys.argv[1], token_type="Bearer", refresh_token=os.environ["BACKUP_DRIVE_REFRESH_TOKEN"], expiry=sys.argv[2])))' \
    "$backup_drive_token" "$(date -u -d '+3500 seconds' +%Y-%m-%dT%H:%M:%SZ)"
)"
unset backup_drive_token
