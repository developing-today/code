# Single-writer SQLite sync and restore alternatives — research matrix

Issue: [#10212](https://github.com/developing-today/code/issues/10212) · Parent: #9135 · Slice: C9135-03 · Statements: S2.8, S2.9
Design basis: `versioned-design.md` §#9135 store placement adapter (S2.7–S2.9) in this folder.
Machine-readable matrix: `sqlite-sync-research-report.json` · Validator: `validate_sqlite_sync_research.py`.

## Status: not measured — no placement winner

No comparable matched local/cloud measurements exist yet. The local matched
redb/Turso run (C9133-LOCAL) and the approved D1/R2 cloud evidence run
(C9133-CLOUD, issue #10187) are still open blockers, and the per-surface store
authority inventory (C9135-01) is not complete. Under the issue's own rule —
_select no backend without evidence_ — this record compares the four
candidates on documented behaviour only and **takes no placement decision**.
Every candidate's `measurements` field reads `not measured`.

## Comparison (documented behaviour; sources in the JSON matrix)

| Candidate  | Authority                                                             | Conflict behaviour                                                       | Recovery / restore                                                                         | Binding limits                                                                           |
| ---------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------- |
| Litestream | The local SQLite file is the sole writer; WAL ships to object storage | None — single writer by construction                                     | WAL replay to a point in time; RPO = replication lag, RTO = restore time (both unmeasured) | Async replication can lose the unshipped WAL tail; restore is batch replay, not failover |
| Turso Sync | libSQL primary is authoritative; embedded replicas push/pull          | Last-push-wins on concurrent offline writes                              | Replica rebuilds by re-sync from the primary (unmeasured)                                  | Needs the Turso/libSQL server; overwrite resolution suits single-writer-per-dataset data |
| D1         | Cloudflare single primary per database serialises writes              | None client-side; read replicas are eventually consistent                | Time Travel bookmark restore within the plan retention window (unmeasured)                 | Documented per-database size/query/rows limits; per-row read/write pricing               |
| redb       | One embedded process writes one file under ACID transactions          | None inside the file; multi-host writes are out of scope for redb itself | File-level copy/backup only; no built-in PITR or replication                               | Rust-embedded, no SQL; cannot serve network/multi-host surfaces unaided                  |

## What would change this record

1. C9133-LOCAL lands a matched laptop redb/Turso run on one corpus digest
   (see `benchmark-plan.json` in this folder for the contract).
2. C9133-CLOUD / #10187 lands the approved D1/R2 cloud evidence run.
3. C9135-01 completes the per-surface store authority inventory.

Only then may a follow-on issue request a placement decision; until then the
current store authorities stand (rollback clause of #10212: do not change
placement; mark this report superseded if source behaviour changes).

## Evidence

- Litestream: https://litestream.io/how-it-works/
- Turso Sync: https://docs.turso.tech/sync/usage
- D1 limits: https://developers.cloudflare.com/d1/platform/limits/
- redb: https://docs.rs/redb/4.3.0/redb/
- Local contract: `benchmark-plan.json` (this folder)

Validator run (oracle: research-matrix) is recorded on issue #10212.
