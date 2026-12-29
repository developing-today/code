# queue-backup runbook

The live `fleet-queue` store is Cloudflare D1 `fleet-queue`
(`c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`), reached by native clients over
Hrana/libSQL via `d1-gateway`; the former live Turso `fleet-queue`
database was deleted on 2026-12-24. Following the 2026-12-27 cutover
(#32787), active production backups are verified SQL archives on private
Google Drive (`infra/fleet-queue-backup/docs/DRIVE-SNAPSHOT.md`), and
the historic Cloudflare D1 `fleet-queue-backup` copy is frozen (no
backup database is written). This runbook covers the local SQLite-file
export and restore drill; active production backup wiring now lives in
`infra/fleet-queue-backup/` (see below).

## The path

1. **Source.** A SQLite file of the queue store: the broker host's local
   replica file, copied (never moved) to the export host. `export_d1.py`
   opens it read-only.
2. **Export.** `export_d1.py` writes a SQL dump + manifest. The dump is
   verified standalone (fresh load, identical schema fingerprint and
   per-table counts) before it is written anywhere.
3. **D1 copy (local drill stand-in).** In the local drill, `restore_drill.py`
   loads the dump into a temporary SQLite database representing the D1 copy
   and verifies counts and schema against the manifest. D1 is SQLite; a dump
   that loads into vanilla SQLite with matching counts is the fidelity bar
   (the historic production `fleet-queue-backup` D1 database is frozen; active
   production backups are verified Drive SQL archives).
4. **Restore (local drill).** The dump is loaded into a scratch SQLite
   file; the drill verifies counts and schema against the manifest and
   proves a claim against the restored store. Active production recovery
   uses the Drive snapshot restore procedure in
   `infra/fleet-queue-backup/docs/RUNBOOK.md` and `DRIVE-SNAPSHOT.md`
   (or live D1 Time Travel for precise in-place recovery).

## The local drill (landed, runs anywhere with python3)

Against any queue-shaped database file — the test fixture is built
from the DDL of record in `turso_queue/core.rs`:

```sh
python3 infra/queue-backup/bin/export_d1.py \
  --source queue-replica.db --out queue-d1.sql
python3 infra/queue-backup/bin/restore_drill.py \
  --dump queue-d1.sql --manifest queue-d1.sql.manifest.json \
  --out restored-scratch.db
```

`restore_drill.py` also accepts `--worker ID` (default `restore-drill`) and
refuses to overwrite an existing `--out` path. The drill fails non-zero,
naming the check, when: `--out` already exists; the dump's SHA-256 differs
from the manifest; the D1 copy's counts or schema differ from the manifest;
the restored store's counts or schema differ; or no claimable task can be
claimed exactly once (pass `--allow-empty` only for a store that
legitimately holds no claimable task — the report then records that the
claim step was vacuous).

What the local drill does not prove: a broker-mediated claim. Its claim
check runs the claim's conditional-UPDATE core (queued branch) directly
against the restored file. For active production recovery and verification,
see `infra/fleet-queue-backup/docs/RUNBOOK.md` and `DRIVE-SNAPSHOT.md`.

## Production wiring (superseded by `infra/fleet-queue-backup/`)

Production backup wiring lives under `infra/fleet-queue-backup/`
(see `infra/fleet-queue-backup/README.md`,
`infra/fleet-queue-backup/docs/RUNBOOK.md`, and
`infra/fleet-queue-backup/docs/DRIVE-SNAPSHOT.md`) and is registered in
`doc/fleet-schedule-registry.md`:

1. Following the 2026-12-27 cutover (#32787), active scheduled backups
   are verified SQL archives on private Google Drive created by
   `.github/workflows/fleet-queue-backup-d1.yml` at `15 2 * * *` UTC;
   the `45 10,16,22 * * *` UTC slots check Drive freshness only (plus
   `workflow_dispatch`).
2. The historic backup D1 database (`fleet-queue-backup`) copy is frozen
   (no backup database is written), and all three laptop systemd timers
   (`fleet-queue-backup-export.timer`,
   `fleet-queue-backup-export-d1.timer`, and
   `fleet-queue-backup-d1-home.timer`) are retired — do not enable them.
3. Refer to `infra/fleet-queue-backup/docs/RUNBOOK.md` and
   `doc/fleet-schedule-registry.md` for active Drive restore steps,
   freshness checks, and schedule status.

No step here reads or prints a credential value; tokens move through
the fleet's existing named-secret paths only.
