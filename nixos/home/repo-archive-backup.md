# Adopt the managed repo-archive writer

This opt-in replaces only the local repo-archive user service, not the
GitHub bundle publisher or any Turso backup. It keeps the existing source,
local Restic repository, lock, success marker and schedule. It targets
the existing encrypted repository on the dedicated `backupdrive` remote,
with no object-storage credentials or automatic repository initialization.

1. Record the current service's effective ExecStart, timer, source,
   destination and most recent successful run. Confirm no copy or backup
   is active. Verify the actual Drive folder's identity and sharing with
   the backup account owner. Compare historical recovery points with the
   old sources; an unavailable old repository is not evidence of coverage.
2. In host configuration set `services.laptop-backups.repoArchive.driveRepo`
   to the existing operator-approved `rclone:backupdrive:…` repository;
   leave `applyRetention` off. Keep the old script available for rollback.
   Check authenticated `restic --no-lock cat config` and snapshot
   discovery against both existing destinations without initiating a backup.
3. Activate the narrowly scoped service change through the normal host
   deployment process once authorized. Do not manually start the backup
   as a probe. Verify the effective service and next scheduled time. After
   the first natural run, check the successful exit, marker freshness and
   new encrypted Drive snapshot. Restore a selected small witness to
   isolated scratch and compare it to the expected content.
4. Do not prune or retire older sources based on a clean repository check
   alone. After restore and history coverage are verified, the owner may
   explicitly restore the pre-existing 7-last/7-daily/4-weekly retention
   by setting `applyRetention = true`. The managed writer applies this
   to its daily tag only, after both backups and repository checks pass.

If activation is unsuccessful, unset `driveRepo` and use the previous
service path. Do not recreate a missing remote to make the job appear green.

## Schedule registry

The daily `repo-archive-backup.timer` cadence (`OnCalendar=*-*-* 05:15:00`,
`Persistent=true`, `RandomizedDelaySec=15m`, declared in
`nixos/home/laptop-backups.nix`) is tracked on Surface 2 of
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md).
Update that registry in the same pass if the timer cadence or unit changes.
