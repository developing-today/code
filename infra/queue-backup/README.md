# queue-backup

Local SQLite-file backup and restore tooling originally built for the
fleet-queue store (#6741) into Cloudflare D1. The live queue store is now
Cloudflare D1 `fleet-queue` (`c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`), reached
by native clients over Hrana/libSQL via `d1-gateway`; the former live Turso
`fleet-queue` database was deleted on 2026-12-24. This is leg 3 of the fleet unification backups slice
(developing-today/code#8584); the repo-side legs (Drive bundles via
`github-backup-drive.timer` replacing retired R2 bundles, plain org
mirrors, Cloudflare rehost, and freshness probe) live in
`infra/github-backup`.

Layout:

- `bin/export_d1.py` — export a queue-store SQLite file to a D1-loadable
  SQL dump plus a manifest (per-table counts, schema fingerprint, dump
  SHA-256). The export self-verifies: the dump must load into a fresh
  vanilla SQLite database with identical counts and schema before
  anything is written.
- `bin/restore_drill.py` — the restore drill: manifest/dump integrity,
  D1-copy load, restore into a scratch store, count + schema checks, and
  a claim check that runs the queue's claim shape (the conditional
  UPDATE of `turso_queue/claim.rs`) against the restored store.
- `bin/queue_backup_common.py` — shared counts / schema / dump helpers.
- `tests/` — self-executing suites:
  `python3 -I infra/queue-backup/tests/test_export_d1.py` and
  `python3 -I infra/queue-backup/tests/test_restore_drill.py`.
- [`docs/RUNBOOK.md`](docs/RUNBOOK.md) — the operating path, the local drill, and the
  production wiring steps.

Status: this directory holds the local SQLite-file export and restore
drill tooling (`bin/export_d1.py`, `bin/restore_drill.py`). Following
the 2026-12-27 cutover (#32787), the active production backup plane is
verified SQL archives on private Google Drive
([`DRIVE-SNAPSHOT.md`](../fleet-queue-backup/docs/DRIVE-SNAPSHOT.md)),
driven by [`.github/workflows/fleet-queue-backup-d1.yml`](../../.github/workflows/fleet-queue-backup-d1.yml)
(daily Drive archive at `15 2 * * *` UTC, Drive freshness checks with
missed-daily `catch-up` publish on exit `42` at `45 10,16,22 * * *` UTC,
plus `workflow_dispatch` with `verify_only` and `drive_snapshot` inputs). The
historic `fleet-queue-backup` D1 database copy is frozen (no backup
database is written), and all three laptop systemd timers
(`fleet-queue-backup-export.timer`, `fleet-queue-backup-export-d1.timer`,
and `fleet-queue-backup-d1-home.timer`) are retired. Production backup
tooling and runbooks live in
[`infra/fleet-queue-backup/`](../fleet-queue-backup/README.md) and are
tracked in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
(Surface 2b and Surface 4; #32787, #14943, #13458).
