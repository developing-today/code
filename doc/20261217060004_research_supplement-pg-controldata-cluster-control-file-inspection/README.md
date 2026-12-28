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

- `pg_control_system() -> record`: Returns the control version, catalog version, system identifier, and last-modified time. It does **not** return the `pg_controldata` cluster-state text.
- `pg_control_init() -> record`: Returns `initdb`-initialized parameters, including data and WAL block/segment sizes, alignment, and the data-checksum version.
- `pg_control_checkpoint() -> record`: Returns selected checkpoint, WAL, timeline, transaction-ID, and checkpoint-time fields.
- `pg_control_recovery() -> record`: Returns selected recovery and backup fields, including the minimum recovery LSN/timeline and backup start/end state.

## 4. Pre-Recovery Inspection Order & Parity

For a recovery investigation, capture the offline view before starting or restarting the cluster for SQL access:

1. **While the cluster is stopped**, run `pg_controldata -D "$PGDATA"` as the cluster-owning OS user and retain the output with the recovery record. This reads the data directory directly, so it works without a running server and is the first inspection step for a stopped cluster. Review the reported cluster state, catalog/control versions, and checkpoint/WAL information before choosing a recovery action; the output is diagnostic evidence, not authorization to run a destructive tool.
2. **Only after the server is running and accepting SQL connections**, collect the SQL view with `pg_control_system()`, `pg_control_init()`, `pg_control_checkpoint()`, and `pg_control_recovery()`. These are online probes: they cannot replace the first step when the server is stopped or cannot accept connections. Record that this second snapshot is taken after startup, since it may describe later control-file state.

The interfaces overlap but are not interchangeable. PostgreSQL documents that the SQL functions provide **most** of the same information, from the same control-file source, as `pg_controldata`; the SQL surface divides the data into four records (system, initialization, checkpoint, and recovery). In particular, `pg_control_system()` exposes the control and catalog version numbers, system identifier, and last-modified timestamp, but not the offline utility's cluster-state text. The SQL functions expose selected fields, not a byte-for-byte or field-for-field copy of the utility output. Use the offline utility for stopped-cluster state and the online functions for a connected server's structured probes.

Access differs as well: `pg_controldata` needs OS-level read access to the cluster data directory (and can be run only by the user who initialized the cluster); the SQL functions need a working connection to the PostgreSQL server and the caller's function privileges. SQL access avoids giving a monitoring process direct filesystem access to `$PGDATA`, but it necessarily depends on the server being available.

## 5. Operational & Spec-Gen Takeaways

- **Offline recovery diagnostics**: Before recovery work on a stopped cluster, capture `pg_controldata` output first. Use it to inspect the state and checkpoint/WAL metadata; do not infer that any recovery command is safe from this output alone.
- **Online monitoring parity**: For a running, connectable cluster, use the four SQL control-data functions as structured, cluster-wide probes. Keep the offline capture and online sample clearly distinguished in recovery records.

Sources: [PostgreSQL `pg_controldata`](https://www.postgresql.org/docs/current/app-pgcontroldata.html); [PostgreSQL control data functions](https://www.postgresql.org/docs/current/functions-info.html#FUNCTIONS-INFO-CONTROLDATA).
