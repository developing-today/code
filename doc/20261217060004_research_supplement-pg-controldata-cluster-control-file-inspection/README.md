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
