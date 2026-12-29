# Fleet queue backups

The live queue database is D1 `fleet-queue` (
`c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`; native gateway
`https://d1-gateway.developing-today.workers.dev/db/fleet-queue`). The nightly backup is a
compressed logical SQL archive on the dedicated private Google Drive;
it never imports into another database. See the [active runbook](docs/RUNBOOK.md)
and [Drive snapshot contract](docs/DRIVE-SNAPSHOT.md) for recovery and verification.

The separate backup D1 database is `fleet-queue-backup`; it and the
old Turso backup home are retained historical copies, not refreshed backups.
The former live Turso `fleet-queue` database was deleted on 2026-12-24.

The three laptop backup timers are retired. The historical wrappers, unit
templates and logical migration utilities remain for provenance and recovery
reference. The former Turso migration and delta tools (`bin/export_to_d1.py`,
`bin/delta_to_d1.py`) and the former D1-mirror verifier
(`bin/verify_backup_d1.py`) do not participate in current Drive backups.
Re-running `systemd/install-units.sh` stages the historical units
without enabling them and explicitly disables all three timers. It does not
delete archives, change credentials, or stop an already-running backup service.
Do not start the legacy services as part of a normal backup or test.

The [Fleet queue backup workflow](../../.github/workflows/fleet-queue-backup-d1.yml)
runs the nightly Drive snapshot (`15 2 * * *` UTC) and read-only freshness
checks (`45 10,16,22 * * *` UTC, plus `workflow_dispatch`); both the active
Surface 4 schedule and the retired laptop timers are tracked in
[`../../doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md).
The [Fleet queue backup tests workflow](../../.github/workflows/fleet-queue-backup-tests.yml)
runs hermetic Python and shell tests. Do not use live databases as test targets.
