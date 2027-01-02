# Cold-store backup system

- Living document · Status: shipped / operating (nightly) · Register entry X6 · Tracking epic: developing-today/code#8805

## Purpose

One nightly cold-store backup across the fleet's data stores — Turso databases,
Supabase, and D1 — with content-addressed artifacts filed to Google Drive, so a
lost laptop or a dead cloud database is a restore, not a loss.

## What landed

- The nightly cold-store run itself: exports each source store, packages the
  artifacts, and files them per the R2 layout design committed beside this doc
  (`cold-store-r2-layout-design-2026-10-25.md`, the original 2026-10-25 design,
  previously only in the lab-cluster goal's files).
- The 2026-10-27 failure fix chain (PRs #1373/#1383 in developing-today/code):
  the Turso step failed when the ~1.13 GB atlas DB dump hit caps; the fix is a
  compressed streaming rebuild plus a repair filter for libsql's malformed
  `/dump` schema rows. The run went "Turso full-house" clean on 2026-10-28,
  and a Supabase S3 gap found that night was closed.
- Subsequent hardening in `pkgs/cold-store-reaper/scripts/`:
  - Isolated 6-step nightly orchestration in `nightly-backup.sh` with durable
    run logs tee'd to `${COLD_STORE_HOME}/logs/nightly-<timestamp>.log` and
    `nightly-latest.log` (#13115).
  - Three-stage streaming Turso dump filter pipeline (`repair_dump.py` #1391,
    `dedupe_dump.py` #12000, `vector_index_dump.py` #12000) plus `COMMIT;`
    trailer verification, deadline/retry-pass budgets (`TURSO_EXPORT_LAST`
    defaulting to `atlas`), and an optional `/v2/pipeline` paged fallback
    (`paged_dump.py`, #19455).

## Rough architecture

`pkgs/cold-store-reaper/scripts/nightly-backup.sh` runs six isolated steps in
order (a failing step records its failure without starving downstream steps,
and the script exits non-zero at the end if any step failed; guarded skips are
not failures). The laptop scheduler reaches it through
`pkgs/cold-store-reaper/scripts/nightly-from-main.sh`, which refreshes a dedicated checkout from
`origin/main` first, so a scheduled run is never pinned to the branch the
shared development checkout happens to sit on (#6581).

1. `cold-store backup-d1` — exports the `cold-store-manifest` D1 database into
   Drive `db-backups/d1/`.
2. `pkgs/cold-store-reaper/scripts/export-d1-gateway.sh` — exports the active
   `fleet-platform` D1 Gateway snapshot (a paginated `cf d1 query` dump via
   `pkgs/cold-store-reaper/scripts/d1-cf-dump.py`; cf has no `d1 export` — #35124 cluster G),
   rebuilds and verifies it with `sqlite3` (`PRAGMA integrity_check = ok`,
   at least one user table), compresses with deterministic `gzip -6 -n`, and
   files it via `cold-store put-backup d1`.
3. `pkgs/cold-store-reaper/scripts/export-turso.sh` — discovers databases via
   the Turso Platform API (skipped cleanly when `TURSO_PLATFORM_API_TOKEN` is
   unset), downloads each `/dump` with `--compressed`, pipes it through
   `repair_dump.py` (unescaped single quotes in `sqlite_schema` virtual-table
   INSERTs, #1391), `dedupe_dump.py` (drops exact duplicate table dumps and
   fails on differing duplicates, #12000), and `vector_index_dump.py` (keeps
   libsql vector `CREATE INDEX` statements recorded while leaving shadow-table
   data intact, #12000), requires a trailing `COMMIT;`, streams through
   `sqlite3` for constant-memory rebuild and `PRAGMA integrity_check = ok`,
   compresses with deterministic `gzip -6 -n`, and files into `db-backups/turso/` via
   `cold-store put-backup turso`. When `TURSO_PAGED_FALLBACK=1`, download
   failures fall back to `paged_dump.py` (#19455) for non-virtual, non-vector
   databases.
4. `cold-store prune-backups --apply` — enforces 30 daily / 12 weekly / 12
   monthly retention across all DBs by trashing (never deleting).
5. `cold-store sync-manifest` — pushes the local manifest ledger to D1.
6. `cold-store status` — prints a status summary including backup freshness
   counts (backed by the `cold-store backup-health` payload freshness guard
   for empty, sparse-collapse, frozen, and overdue anomalies).

## Status

Shipped and operating nightly. Designed 2026-10-25; first recorded failure
2026-10-27, fixed in place; clean full-house run 2026-10-28.

The nightly set also archives `fleet-platform` from the active D1 Gateway
binding. Its same-named Turso database is a stale pre-cutover copy and is kept
in the separate Turso archive stream for lineage. `fleet-mirror` remains on
Turso and stays in that stream. The D1 Gateway export rebuilds and integrity
checks the SQLite snapshot before filing it under `db-backups/d1/`.

## Next steps

- Immediate: none recorded.
- Near-term: none recorded (the permanent streaming repair filter in
  `pkgs/cold-store-reaper/scripts/export-turso.sh` landed as `repair_dump.py`
  alongside `dedupe_dump.py` and `vector_index_dump.py`).
- Long-term: consolidated under the ratified Storage program (P8),
  documented in `doc/living/storage-program.md` (ratified 2026-11-30),
  tracked by developing-today/code#8805 (label `epic/storage`), which now
  serves as the single owning epic for the wider backups family (register X19):
  cold-store nightly, Supabase DIY backups (X7), fleet-backups provisioning
  (#8584), hash-tree scoping, and Backblaze.

## Recorded decisions

- The DIY backup `api` transport deliberately excludes the four Supabase
  platform schemas — `auth`, `storage`, `realtime`, `vault`. The backup
  config's 12-schema list covers every fleet-owned schema; in the
  2026-11-06 pgdump the platform schemas' user-facing tables are all
  empty and only platform bookkeeping (schema_migrations / migrations)
  is nonzero, so the partial list is a decision, not a gap. Recorded
  decision: developing-today/code#6935 (filed 2026-11-07 while killing
  the backup schema-list trap, #5695 / #6619; triage verdict CONFIRMED
  2026-11-09).

## Open follow-ups

- The libsql `/dump` malformed-schema-rows quirk owed an upstream filing
  since 2026-10-27 — now filed as developing-today/code#8811.

## Future ideas not yet specced

- ~~A single owning epic for the whole backups family (register X19 note).~~ _(Resolved by the ratified P8 Storage program in `doc/living/storage-program.md`, tracking epic developing-today/code#8805.)_

## Links

- Register entry X6 (pm-stack/design-register-2026-11-11.md, developing-today/code)
- Design: `cold-store-r2-layout-design-2026-10-25.md` (this directory)
- Nightly orchestration & export scripts: `pkgs/cold-store-reaper/scripts/nightly-backup.sh`, `nightly-from-main.sh`, `export-d1-gateway.sh`, `d1-cf-dump.py`, `export-turso.sh`, `repair_dump.py`, `dedupe_dump.py`, `vector_index_dump.py`, `paged_dump.py`
- Fix PRs: developing-today/code#1373, #1383
- Upstream-quirk filing: developing-today/code#8811

## Schedule-registry cross-reference

Recurring laptop timers and CI verification for the cold-store backup system are tracked in [doc/fleet-schedule-registry.md](../fleet-schedule-registry.md):

- **Surface 2b (laptop systemd timers):** `cold-store-nightly.timer` (`OnCalendar=*-*-* 03:12:00`, `Persistent=true`, `RandomizedDelaySec=15m`, `TimeoutStartSec=360m`) and `cold-store-drill.timer` (`OnCalendar=*-*-01 05:12:00`, `Persistent=true`, `RandomizedDelaySec=15m`, `TimeoutStartSec=15m`, self-gates quarterly).
- **Surface 4 (GitHub Actions schedules):** [`.github/workflows/cold-store-reaper.yml`](../../.github/workflows/cold-store-reaper.yml) (`17 7 * * *` daily UTC + `workflow_dispatch`, 10–20 min per-job timeout).
