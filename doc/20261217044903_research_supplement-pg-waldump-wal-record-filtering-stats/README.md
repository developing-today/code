# PostgreSQL pg_waldump: WAL Record Decoding, Filtering & Full-Page Extraction

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track H (`H373`-`H375`), Batch `21513-b283`
- **Primary Source**: https://www.postgresql.org/docs/current/pgwaldump.html

## 1. Overview & Access Model

`pg_waldump` is a PostgreSQL server-side diagnostic utility that renders a human-readable decoding of a cluster's Write-Ahead Log (WAL) segments for debugging, forensic analysis, and educational inspection. Because it reads WAL files directly from disk rather than connecting over SQL, it must be executed by the OS user that owns the PostgreSQL server installation with read-only access to the data directory or WAL archive.

## 2. Segment Discovery, Tar Archives & Boundaries

- **Positional segment bounds**: `startseg [endseg]` selects the starting (and optional ending) WAL segment file, implicitly determining the search path and timeline.
- **Search path (`-p` / `--path`)**: Accepts a directory containing WAL segments, a directory with a `pg_wal` subdirectory, or a **tar archive** of WAL files. If omitted, `pg_waldump` searches the current directory, `./pg_wal`, and `$PGDATA/pg_wal`. When reading out-of-order segments from a tar archive, temporary files are created under `$TMPDIR` (or alongside the tar archive if `TMPDIR` is unset).
- **LSN and count bounds**: `-s` / `--start` sets the starting WAL LSN (default: first valid record in the earliest file); `-e` / `--end` stops reading at a target LSN; `-n` / `--limit` caps the total number of displayed records.
- **Timeline (`-t` / `--timeline`)**: Overrides the timeline ID in decimal or hexadecimal (for example `17` or `0x11`; defaults to the timeline of `startseg`, or `1`).
- **Live tailing (`-f` / `--follow`)**: After reaching the end of valid WAL, polls once per second for newly written WAL records.

## 3. Record Filtering & Inspection Flags

| Option                                | Behavior                                                                                                                                                                                                     |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `-r rmgr` / `--rmgr=rmgr`             | Restricts output to one or more resource managers (repeatable). Passing `list` prints all valid resource manager names and exits.                                                                            |
| `-R tblspc/db/rel` / `--relation=...` | Filters to records modifying blocks in a specific relation identified by `tablespace_oid/database_oid/relfilenode` (e.g., `1234/12345/12345`).                                                               |
| `-B block` / `--block=block`          | Filters to records modifying a specific block number; **requires** `-R` / `--relation`.                                                                                                                      |
| `-F fork` / `--fork=fork`             | Filters to a specific relation fork: `main`, `fsm` (free space map), `vm` (visibility map), or `init`.                                                                                                       |
| `-x xid` / `--xid=xid`                | Filters to records marked with the given transaction ID.                                                                                                                                                     |
| `-b` / `--bkp-details`                | Outputs detailed information about backup blocks (full-page images).                                                                                                                                         |
| `-w` / `--fullpage`                   | Displays only records that include full-page images (FPIs).                                                                                                                                                  |
| `--save-fullpage=save_path`           | Extracts full-page images encountered in WAL records into `save_path`, naming files using timeline (`%08X`) and LSN (`%08X-%08X`) components.                                                                |
| `-q` / `--quiet`                      | Suppresses normal output except errors; useful for validating that a WAL range parses cleanly without printing every record.                                                                                 |
| `-z` / `--stats[=record]`             | Aggregates WAL volume statistics per resource manager (default) or per record type (`=record`). On non-Windows platforms, sending `SIGINT` (`Ctrl+C`) prints partial statistics computed up to interruption. |

## 4. Operational & Spec-Gen Takeaways

- **Validation without I/O flood**: Combining `-q` with `-s`/`-e` or segment bounds validates WAL stream parseability cleanly in scripts.
- **Targeted corruption triage**: Pairing `-R`, `-B`, `-F`, and `--save-fullpage` isolates every WAL mutation and pre-mutation full-page image for a single suspect page without scanning unrelated tables.
- **Environment variables**: Respects `PGDATA` (default WAL search root), `TMPDIR` (tar archive scratch space), and `PG_COLOR` (`always`, `auto`, `never`).
