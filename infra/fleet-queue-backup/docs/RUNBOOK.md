# Fleet queue backup runbook

**Active backup:** [verified SQL archives on private Google Drive](DRIVE-SNAPSHOT.md).
**Live queue database:** D1 `fleet-queue`. The former live Turso `fleet-queue`
database was deleted on 2026-12-24 and is not a fallback.

The GitHub Actions workflow `.github/workflows/fleet-queue-backup-d1.yml`
(`15 2 * * *` daily export at 02:15 UTC, `45 10,16,22 * * *` freshness checks
at 10:45, 16:45 and 22:45 UTC, plus `workflow_dispatch`; 45-minute timeout;
see [doc/fleet-schedule-registry.md](../../../doc/fleet-schedule-registry.md))
creates the daily Drive archive and verifies freshness. Its filename is
historical; no backup database is written.

### Check without exporting

```bash
gh workflow run fleet-queue-backup-d1.yml -R developing-today/code --ref main \
  -f verify_only=true -f drive_snapshot=false
```

Look for `FLEET_QUEUE_DRIVE_FRESHNESS_OK`. To request a fresh archive
deliberately, set both inputs to true. An incomplete folder without
`verified.json` is not a backup. Preserve the prior verified archive
during repair.

### Restore safely

Use the manifest and download instructions in [Drive snapshots](DRIVE-SNAPSHOT.md).
Restore only into a fresh scratch SQLite database first, check its digest,
integrity, foreign keys and table counts, then inspect representative queued jobs
and leases. Do not restore onto production or activate old leases as a drill.
An archive is logical, not a transactionally consistent live snapshot;
use the live database's Time Travel when precise in-place recovery is needed.

### Retired laptop and database copies

The historic Backup D1 database is `fleet-queue-backup`; its existing copy
and the Turso archive are frozen. Do not enable
`fleet-queue-backup-export.timer`, `fleet-queue-backup-export-d1.timer`
or `fleet-queue-backup-d1-home.timer`. Verify on AMD using
`systemctl --user list-timers --all 'fleet-queue-backup-*'` and
`systemctl --user is-enabled <timer>`. Old deployment and scratch D1
drill instructions are retained in the [pre-cutover runbook](https://github.com/developing-today/code/blob/ec05e9e91a3e230d520f9e5cd14d4cfa23d02105/infra/fleet-queue-backup/docs/RUNBOOK.md)
for history only; do not execute them as normal backup or drill steps.
