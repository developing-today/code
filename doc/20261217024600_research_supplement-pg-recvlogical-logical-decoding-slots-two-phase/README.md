# Research Supplement: PostgreSQL `pg_recvlogical` Logical Decoding Client

- **Batch**: `21513-b279` (`Track H`, cells `H367`-`H369`)
- **Primary Source**: PostgreSQL Documentation -- `pg_recvlogical` (`https://www.postgresql.org/docs/current/app-pgrecvlogical.html`)
- **Scope**: Additive, docs-only reference covering `pg_recvlogical` slot lifecycle actions, two-phase and failover slot creation flags, `--fsync-interval` durability boundaries, and `SIGHUP` log rotation.

## 1. Purpose and Action Modes

`pg_recvlogical` controls PostgreSQL logical decoding replication slots and streams decoded change data over the streaming replication protocol to a local file or standard output. Every invocation must select at least one of three action modes:

| Action Flag     | Required Companion Flags                            | Combinable?                      | Operational Role                                                                                  |
| :-------------- | :-------------------------------------------------- | :------------------------------- | :------------------------------------------------------------------------------------------------ |
| `--create-slot` | `--slot` (`-S`), `--dbname` (`-d`)                  | Can combine with `--start`       | Creates a logical replication slot using `--plugin` (`-P`, default `test_decoding`).              |
| `--start`       | `--slot` (`-S`), `--dbname` (`-d`), `--file` (`-f`) | Can combine with `--create-slot` | Streams changes starting at `--startpos` (`-I`, default `0/0`) until signal or `--endpos` (`-E`). |
| `--drop-slot`   | `--slot` (`-S`)                                     | Standalone only                  | Drops the named logical replication slot; cannot be combined with `--create-slot` or `--start`.   |

When `--create-slot` is invoked alongside `--if-not-exists`, an already-existing slot does not raise an error, enabling idempotent provisioning wrappers.

## 2. Two-Phase Commit and Failover Slot Options

When creating a slot with `--create-slot`, two flags govern transactional visibility and high-availability continuity:

- **`-t` / `--enable-two-phase`**: Enables decoding of prepared transactions (`PREPARE TRANSACTION`) at prepare time rather than deferring all changes until `COMMIT PREPARED`.
- **`--enable-failover`**: Marks the logical slot as eligible for synchronization to physical standbys so logical consumers can resume after a planned switchover or failover without rebuilding the slot from scratch.

## 3. Streaming Resilience, Flush Cadence, and Durability Risks

During `--start`, `pg_recvlogical` reconnects and retries automatically after transient connection loss unless `-n` / `--no-loop` is supplied. Progress feedback and disk persistence are governed by `-F` / `--fsync-interval`:

- **Default interval (`10` seconds)**: `pg_recvlogical` flushes output with `fsync()` at the configured interval and reports the flushed LSN back to the PostgreSQL server so WAL retention can advance safely.
- **Disabling `fsync()` (`--fsync-interval=0`)**: Setting `0` disables `fsync()` calls while still reporting progress to the server. In a host crash or power loss, WAL segments already released on the primary may correspond to unpersisted output on the client, creating a silent data-loss window.

## 4. Zero-Downtime Output Rotation and Clean Shutdown

- **`SIGHUP` log rotation**: Sending `SIGHUP` instructs `pg_recvlogical` to close the current `--file` descriptor and reopen it by path. Operators can rename the active output file and signal `SIGHUP` to rotate capture logs without interrupting the replication stream.
- **Graceful exit (`SIGINT` / `SIGTERM`)**: On `SIGINT` or `SIGTERM`, `pg_recvlogical` flushes pending data, closes the connection cleanly, and exits with status `0`.

## 5. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It documents upstream PostgreSQL `pg_recvlogical` semantics for downstream design and integration review without modifying runtime code or claiming build execution.

| Action Flag     | Required Companion Flags                            | Combinable?                      | Operational Role                                                                                  |
| :-------------- | :-------------------------------------------------- | :------------------------------- | :------------------------------------------------------------------------------------------------ |
| `--create-slot` | `--slot` (`-S`), `--dbname` (`-d`)                  | Can combine with `--start`       | Creates a logical replication slot using `--plugin` (`-P`, default `test_decoding`).              |
| `--start`       | `--slot` (`-S`), `--dbname` (`-d`), `--file` (`-f`) | Can combine with `--create-slot` | Streams changes starting at `--startpos` (`-I`, default `0/0`) until signal or `--endpos` (`-E`). |
| `--drop-slot`   | `--slot` (`-S`)                                     | Standalone only                  | Drops the named logical replication slot; cannot be combined with `--create-slot` or `--start`.   |
