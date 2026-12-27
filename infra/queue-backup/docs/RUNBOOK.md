# queue-backup runbook

The live `fleet-queue` store is Cloudflare D1 `fleet-queue`
(`c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`), reached by native clients over
Hrana/libSQL via `d1-gateway`; the former live Turso `fleet-queue`
database was deleted on 2026-12-24. Its backup copy lives in Cloudflare
D1 `fleet-queue-backup` — same SQLite family — where it also serves as
the analytics copy. This runbook covers the local SQLite-file export and
restore drill; active production D1-to-D1 wiring now lives in
`infra/fleet-queue-backup/` (see below).

## The path

1. **Source.** A SQLite file of the queue store: the broker host's local
   replica file, copied (never moved) to the export host. `export_d1.py`
   opens it read-only.
2. **Export.** `export_d1.py` writes a SQL dump + manifest. The dump is
   verified standalone (fresh load, identical schema fingerprint and
   per-table counts) before it is written anywhere.
3. **D1 copy.** The dump is loaded into the D1 database. D1 is SQLite;
   a dump that loads into vanilla SQLite with matching counts is the
   fidelity bar, and the manifest is the record of what was loaded.
4. **Restore (local drill).** The dump is loaded into a scratch SQLite
   file; the drill verifies counts and schema against the manifest and
   proves a claim against the restored store. Active production recovery
   uses the CF-3 D1-to-D1 restore drill in `infra/fleet-queue-backup/`.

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

The drill fails non-zero, naming the check, when: the dump's SHA-256
differs from the manifest; the D1 copy's counts or schema differ from
the manifest; the restored store's counts or schema differ; or no
claimable task can be claimed exactly once (pass `--allow-empty` only
for a store that legitimately holds no claimable task — the report then
records that the claim step was vacuous).

What the local drill does not prove: a broker-mediated claim. Its claim
check runs the claim's conditional-UPDATE core (queued branch) directly
against the restored file. The broker form is step 4 of the production
drill below.

## Production wiring (superseded by `infra/fleet-queue-backup/`)

Production D1 backup wiring landed under `infra/fleet-queue-backup/`
(see `infra/fleet-queue-backup/README.md` and
`infra/fleet-queue-backup/docs/RUNBOOK.md`) and is registered in
`doc/fleet-schedule-registry.md`:

1. The backup D1 database (`fleet-queue-backup`) is provisioned.
2. The former Turso-source timer (`fleet-queue-backup-export.timer`)
   was disabled on 2026-11-27 and superseded by
   `fleet-queue-backup-export-d1.timer` (#14943, D1 `fleet-queue` ->
   backup D1 `fleet-queue-backup`), the weekly class-D reverse leg
   `fleet-queue-backup-d1-home.timer` (#13458), and the scheduled cloud
   workflow `.github/workflows/fleet-queue-backup-d1.yml` (`15 2 * * *` and `45 10,16,22 * * *` UTC).
3. Refer to `infra/fleet-queue-backup/docs/RUNBOOK.md` and
   `doc/fleet-schedule-registry.md` for active restore-drill commands
   and CF-2 (#14942) live-source authority status.

No step here reads or prints a credential value; tokens move through
the fleet's existing named-secret paths only.
