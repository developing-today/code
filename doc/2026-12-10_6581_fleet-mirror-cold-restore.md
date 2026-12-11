# #6581 fleet-mirror cold restore check

Observed: 2026-12-10T15:42Z. The dated Drive archive was restored into a
temporary local directory; all database reads were local or read-only.
No live Turso rows, archive files, or production settings were changed.

## Archive and restore

The newest `fleet-mirror` entry returned by
`pkgs/cold-store-reaper/cold-store list-backups --db turso` was:

| Field                    | Value                                                              |
| ------------------------ | ------------------------------------------------------------------ |
| Archive                  | `turso-20261210T093108Z-fleet-mirror.db.gz`                        |
| Drive file ID            | `1WmOTyzIp3Vn_8K5np77iD1W_6gKSdGY1`                                |
| Compressed bytes         | 28,545,721                                                         |
| Compressed SHA-256       | `8d55d8f3f3bf8a99a5d987d6583822156ec4735299fcf91a52f09ef34aebe6a6` |
| Restored SQLite bytes    | 176,697,344                                                        |
| Restored SQLite SHA-256  | `e93d42a000e637fc3460e7b5348d594df542091e39e7b095238b5bb529e45e81` |
| `PRAGMA integrity_check` | `ok`                                                               |
| Application tables       | 25                                                                 |
| `agent_mirror_*` tables  | 24                                                                 |

Retrieval used the exact-name path:

```sh
pkgs/cold-store-reaper/cold-store get-backup turso \
  turso-20261210T093108Z-fleet-mirror.db.gz "$tmp/fleet-mirror.db.gz"
gzip -dc "$tmp/fleet-mirror.db.gz" > "$tmp/fleet-mirror.db"
```

The cold-store CLI reported the compressed size and SHA-256 shown above.
The restored file was opened with SQLite `mode=ro` for the integrity check
and table counts.

## Comparison with the active mirror

At 2026-12-10T15:42Z, the live read-only
`pm-stack/quota-check/turso-mirror-read.py --db fleet-mirror` query found
24 `agent_mirror_*` tables. For each table, a `SELECT count(*)` result
matched the restored archive:

| Side                            | Tables | Rows across those tables |
| ------------------------------- | -----: | -----------------------: |
| Drive restore                   |     24 |                  222,761 |
| Active `fleet-mirror`           |     24 |                  222,761 |
| Missing tables                  |      0 |                        — |
| Per-table row-count differences |      0 |                        — |

The active `agent_mirror_export_state` table has 22 rows, all `ok`, with
latest `last_run_at` `2026-11-07T04:07:12.425729+00:00`. This is a frozen
mirror snapshot; the Dec 10 Drive archive is a restorable copy of that
active snapshot by table shape and row count.

## Evidence boundary

This verifies that one dated cold archive can be restored and that all
24 mirrored tables have the same row counts as the active frozen
`fleet-mirror` database. It does not compare row values or schema
definitions. It does not establish parity with the removed Supabase
source. It does not prove the backup-of-record routing decision at
cutover or future retention. The remaining #6581 retention acceptance
criterion stays open; the first scheduled `ci_events` prune
verification remains after the 2026-12-11 04:17 UTC run.
