#!/usr/bin/env bash
# Managed local + dedicated backup Drive Restic job. Existing repos only.
set -euo pipefail
umask 077

log() { printf 'repo-archive-backup: %s\n' "$*"; }
fail() {
  log "FAILED $*" >&2
  exit 1
}

tree="$HOME/repo-archive"
root="$HOME/backups/restic"
local_repo="$root/repo-archive"
drive_repo="${REPO_ARCHIVE_DRIVE_REPO:-}"
retention="${REPO_ARCHIVE_APPLY_RETENTION:-0}"
marker="$root/.last-success-epoch"

case "$drive_repo" in
rclone:backupdrive:?*) ;;
*) fail 'configure an existing dedicated backupdrive Restic repository' ;;
esac
case "$retention" in
0 | 1) ;;
*) fail 'invalid retention selection' ;;
esac
[ -d "$tree" ] || fail 'source directory is absent'
for executable in fleet restic rclone flock; do
  command -v "$executable" >/dev/null || fail "missing $executable"
done

mkdir -p "$root"
exec 9>"$root/.repo-archive-backup.lock"
if ! flock -n 9; then
  log 'SKIP another run holds the lock'
  exit 0
fi

RESTIC_PASSWORD="$(fleet secrets get --upstream restic.repo-archive-password 2>/dev/null)" ||
  fail 'Restic password lookup failed'
[ -n "$RESTIC_PASSWORD" ] || fail 'Restic password is empty'
export RESTIC_PASSWORD

# Access failures, wrong targets, and bad credentials do not authorize init.
restic --no-lock -r "$local_repo" cat config >/dev/null 2>&1 ||
  fail 'existing local repository unreadable'
restic --no-lock -r "$drive_repo" cat config >/dev/null 2>&1 ||
  fail 'existing backup Drive repository unreadable'

backup_and_check() {
  local label="$1" repo="$2"
  restic -r "$repo" backup "$tree" --tag repo-archive-daily >/dev/null 2>&1 ||
    fail "backup failed: $label"
  restic -r "$repo" check >/dev/null 2>&1 || fail "check failed: $label"
  log "backup and check OK: $label"
}
backup_and_check local "$local_repo"
backup_and_check drive "$drive_repo"

# Opt in only once the retained recovery history and restore are verified.
# Never run retention on either repository if either backup/check failed.
if [ "$retention" = 1 ]; then
  for repo in "$local_repo" "$drive_repo"; do
    restic -r "$repo" forget --tag repo-archive-daily \
      --keep-last 7 --keep-daily 7 --keep-weekly 4 --prune >/dev/null 2>&1 ||
      fail 'explicit retention failed'
  done
fi

tmp="$(mktemp "$root/.last-success-epoch.XXXXXXXX")"
trap 'rm -f -- "$tmp"' EXIT
date +%s >"$tmp"
mv -f -- "$tmp" "$marker"
log 'OK local + dedicated backup Drive (Restic)'
