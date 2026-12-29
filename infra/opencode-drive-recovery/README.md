# OpenCode dedicated Drive recovery pilot

This is a manually dispatched, **read-only** small-database recovery drill. It
is not a publisher, does not create a Restic lock or public/local HTTP
endpoint, and never uploads an artifact. The workflow is limited to
`developing-today/code` at `main` and must be inactive until an authorized
operator creates the protected `opencode-drive-recovery` Actions environment
with a main-only deployment policy and required reviewer. Because it is
manual-only, it is not listed as a cron entry in
[`../../doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
(the upstream `opencode-db-backup.timer` is inventoried there on Surface 2).

Set the environment variables `OPENCODE_RECOVERY_ENABLED=true`,
`OPENCODE_RECOVERY_DRIVE_FOLDER_ID` (the dedicated Restic directory),
`OPENCODE_RECOVERY_DRIVE_OWNER_ID` (the Drive permission ID of its verified
owner through the migration tree), and `OPENCODE_RECOVERY_BWS_SECRET_ID` (the
ID of the existing `restic.repo-archive-password` item). Reuse the named
`BACKUP_DRIVE_CLIENT_ID`, `BACKUP_DRIVE_CLIENT_SECRET`,
`BACKUP_DRIVE_REFRESH_TOKEN`, and `BWS_ACCESS_TOKEN` credentials only if
authorized for this runner. Prefer environment-scoped read-only credentials.
Do not change the publisher's secrets to enable this drill. If Google's
refresh result cannot attest exactly `drive.readonly`, execution stops
before listing Drive. The rclone process gets only the expiring access token,
not the refresh token, client secret, or Bitwarden credential.

The fixed folder chain must match the pin and owner at every level and only
contain user ACL entries within the approved ancestor audience. The check
selects the newest qualifying tagged snapshot within 48 hours and runs a
metadata-only Restic check. It then dumps only `opencode-local.db` to
short-lived scratch, with metadata and kernel file-size checks, and runs
SQLite `integrity_check`. The pilot budget defaults to 32 MiB and cannot
exceed 64 MiB. Its positive receipt explicitly says **small database only**.
It does not read all repository data, prove recovery of `opencode.db`,
or authorize deleting any source backup. It never emits raw restic, Drive,
Bitwarden, or SQLite diagnostics.

## Primary database: separate approval and runner

The primary DB was measured at about 57 GB. [Standard Linux GitHub runners
list 14 GB total SSD](https://docs.github.com/en/actions/reference/runners/github-hosted-runners);
none is assumed suitable. This workflow checks scratch availability using
actual snapshot metadata, never opens the primary data stream, and has no
larger-runner fallback. A separate approved full restore needs private
ephemeral scratch with room for the database plus measured headroom, enough
bandwidth/time for a verified run, and permission for any larger runner or
egress charges. Use the same pinned read-only repository scope; restore that
single file only, check its expected byte count and SQLite integrity, and
remove scratch without publishing database bytes. Require that independent
receipt and retention/history parity before retiring the source.
