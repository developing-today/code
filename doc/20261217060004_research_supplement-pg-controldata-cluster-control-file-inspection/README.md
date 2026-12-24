# PostgreSQL pg_controldata & SQL Control-File Inspection Functions

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track H (`H376`-`H378`), Batch `21513-b285`
- **Primary Source**: https://www.postgresql.org/docs/current/app-pgcontroldata.html
- **Secondary Source**: https://www.postgresql.org/docs/current/functions-info.html

## 1. Purpose & Cluster-Wide Scope

`pg_controldata` is a PostgreSQL server-side utility that reads and displays cluster-wide control information stored in `pg_control` -- including metadata initialized at `initdb` time (such as the catalog version) as well as live Write-Ahead Logging (WAL) and checkpoint processing state. Because this metadata is cluster-wide, it applies to the entire PostgreSQL instance rather than any single database.

## 2. Invocation, Permissions & Environment Variables

```sh
pg_controldata [ option ] [ [ -D | --pgdata ] datadir ]
```

| Option / Env Var                  | Semantics                                                                          |
| --------------------------------- | ---------------------------------------------------------------------------------- |
| `-D datadir` / `--pgdata=datadir` | Path to the PostgreSQL data directory; may also be passed as a positional argument |
| `PGDATA`                          | Default data directory location when `-D` / `datadir` is omitted                   |
| `PG_COLOR`                        | Controls colorized diagnostic messages (`always`, `auto`, `never`)                 |
| `-V` / `--version`                | Prints `pg_controldata` version and exits                                          |
| `-?` / `--help`                   | Prints CLI usage help and exits                                                    |

**OS access requirement**: Because `pg_controldata` reads the cluster's data directory directly from disk (working even when the server is stopped or undergoing recovery), it can only be executed by the OS user that initialized/owns the PostgreSQL cluster.

## 3. Online SQL Counterparts (`functions-info`)

When a PostgreSQL instance is online and accepting SQL connections, PostgreSQL also exposes control-file state through built-in system information functions (Section 9.28):

- `pg_control_system() -> record`: Returns current control-file system state (cluster state, system identifier, catalog/control versions).
- `pg_control_init() -> record`: Returns `initdb`-initialized cluster parameters (block size, WAL segment size, data checksums version, alignment/encoding invariants).

## 4. Operational & Spec-Gen Takeaways

- **Offline recovery diagnostics**: Use `pg_controldata` before running invasive recovery tools (`pg_rewind`, `pg_resetwal`, or base-backup verification) to verify cluster state, catalog version, and checkpoint/WAL alignment on a stopped cluster.
- **Online monitoring parity**: Automated health checks running over SQL should prefer `pg_control_system()` and `pg_control_init()` instead of shelling out to `pg_controldata`, avoiding direct filesystem access to `$PGDATA`.

## 5. Pre-Recovery Inspection Order: Offline First, Then Online (issue #27153)

The inspection order is explicit and not interchangeable: **offline before
online**. A cluster that needs recovery inspection is, by definition, one
that may not accept SQL connections, so the first probe must not depend on
the server running.

### Step 1 — Offline, on the stopped cluster: `pg_controldata`

Run as the OS user that owns the data directory, before starting the server
and before any invasive recovery tool (`pg_rewind`, `pg_resetwal`, restore):

```sh
pg_controldata -D <datadir> | tee pg_controldata-pre-recovery.txt
```

Record and check, in this order:

1. **Database cluster state** — e.g. `shut down`, `in production`,
   `in archive recovery`, `in crash recovery`. This field decides what
   recovery is even applicable, and it has **no SQL equivalent** (see the
   parity table below); the offline run is the only chance to capture it
   before a start attempt changes it.
2. **Database system identifier** and **catalog version number** — confirm
   this data directory is the cluster you think it is, and that the binaries
   you are about to use match its catalog version. A mismatch is a stop.
3. **Latest checkpoint location / REDO location / TimeLineID** and
   **time of latest checkpoint** — where recovery will start from, and on
   which timeline. Compare the timeline against the source/primary before
   trusting this copy.
4. **Minimum recovery ending location** and **backup start/end locations** —
   whether a base backup taken from this cluster was ever completed
   (`End-of-backup record required`); an incomplete backup is not a restore
   source.
5. **Data page checksum version** and the `initdb`-time invariants (block
   size, WAL segment size) — confirm they match the build you will recover
   with.

Save the full output with the incident/change record. If `pg_controldata`
itself errors (unreadable or CRC-mismatched control file), stop: that is a
restore-from-backup situation, not a start-and-see situation.

### Step 2 — Only once the cluster accepts connections: SQL probes

After the server is up (or on an already-running cluster being monitored),
use the SQL counterparts instead of shelling out to the data directory:

```sql
SELECT * FROM pg_control_system();  -- pg_control_version, catalog_version_no,
                                    -- system_identifier, pg_control_last_modified
SELECT * FROM pg_control_init();    -- max_data_alignment, database_block_size,
                                    -- blocks_per_segment, wal_block_size,
                                    -- bytes_per_wal_segment, max_identifier_length,
                                    -- max_index_columns, max_toast_chunk_size,
                                    -- large_object_chunk_size, bigint_timestamps,
                                    -- float4/float8 pass-by-value,
                                    -- data_page_checksum_version
```

Cross-check `system_identifier` and `catalog_version_no` against the Step 1
capture: they must be identical. A difference means you are connected to a
different cluster than the one you inspected offline — stop and reconcile
before proceeding. For checkpoint/recovery state online, the remaining two
functions complete the set: `pg_control_checkpoint()` (checkpoint/REDO
locations, timeline, next/oldest XIDs, checkpoint time) and
`pg_control_recovery()` (minimum recovery end location/timeline, backup
start/end locations, end-of-backup flag).

### Parity differences, named

Upstream describes the SQL functions as providing *most of the same
information, from the same source*, as `pg_controldata`. The differences
that matter operationally:

| Aspect | `pg_controldata` (offline) | `pg_control_system()` / `pg_control_init()` (online) |
| --- | --- | --- |
| Server state required | None — works on a stopped cluster or one in recovery | Server running and accepting SQL connections |
| Access path | OS user owning `$PGDATA`, direct filesystem read of `pg_control` | A SQL connection; no filesystem access needed |
| Coverage | One report: system, init, checkpoint, and recovery state together | Split across four functions — the two named here cover system + init state only; checkpoint and recovery state need `pg_control_checkpoint()` / `pg_control_recovery()` |
| Cluster state | **Database cluster state** (`shut down`, `in production`, `in crash recovery`, …) is reported | No equivalent column in any of the four functions — unrecoverable after the fact if not captured offline first |
| Form | Human-readable text report; capture it verbatim as evidence | Typed `record` columns, suited to automated monitoring and assertions |
| Freshness | Snapshot of the control file at read time; on a running server it can lag in-memory state | Read through the running server; the right source for live monitoring |

Consequence for specs and runbooks: pre-recovery inspection is specified as
Step 1 then Step 2, never the reverse, and any automated check that runs
over SQL must not claim cluster-state coverage it cannot have.

## 6. Disposition

Documentation only (issue #27153); no production change. The offline-first
order and the parity table above are the deliverable; any recovery action
taken with this information is a separate, operator-owned change.
