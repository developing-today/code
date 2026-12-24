# `rqlite` (`v9.0`–`v10.10.2`, 2025–2026): Raft-Replicated SQLite, CDC, Non-Blocking Snapshots, Deterministic Seeding, and Security Hardening

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r2` (Deep Dive)
- **Batch**: `research-library-lane4-b046-v1`
- **Last Verified**: 2026-12-23
- **Issue Reference**: `Refs #20785`

## Executive Summary

[`rqlite`](https://github.com/rqlite/rqlite/blob/master/CHANGELOG.md) is a lightweight, single-binary distributed relational database written in Go that wraps **SQLite** as a Raft finite-state machine (HashiCorp Raft + `bbolt` log store). Between September 2025 and December 15, 2026, `rqlite` shipped two major generations—**`v9.0.0`** (Change Data Capture + O(1) fast startup) and **`v10.0.0`–`v10.10.2`** (non-blocking Raft snapshotting, Castagnoli CRC32 integrity verification, built-in `/console` web app, Go `1.27` + SQLite `3.55.0`, OTLP metrics, and **engine-level deterministic seeding** eliminating SQL rewriting for `RANDOM()`, `datetime('now')`, automatic row IDs, and `ANALYZE`) ([rqlite CHANGELOG](https://github.com/rqlite/rqlite/blob/master/CHANGELOG.md)).

For `developing-today/code`, `rqlite` occupies a pragmatic operational sweet spot between single-node SQLite/Turso and heavyweight multi-shard stores (CockroachDB/TiDB): zero external dependencies, linearizable Raft reads (Ongaro §6.4), S3/GCS auto-backup/restore, and an HTTP JSON API suited for cluster metadata, homelab control planes, and small-to-medium replicated state.

## Major Release Evolution (`v8.37` -> `v9.x` -> `v10.10.2`)

| Release                    | Date                         | Architectural & Operational Milestones                                                                                                                                                                                                                                                                               |
| :------------------------- | :--------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `v8.37.0`                  | 2025-05-01                   | Automatic live reload of X.509 TLS certificates/keys for HTTP and inter-node Raft                                                                                                                                                                                                                                    |
| **`v9.0.0`**               | 2025-09-15                   | **Change Data Capture (CDC)**: streams row changes (`before`/`after` maps, commit timestamps, regex table filters, BoltDB-backed compressed FIFO, cluster-wide HWM broadcast) to HTTP/stdout sinks                                                                                                                   |
| `v9.2.0`                   | 2025-10-31                   | **Constant-time startup**: skips full Raft snapshot restore on boot when local DB matches clean CRC32 marker; GB-scale databases start nearly instantly                                                                                                                                                              |
| **`v10.0.0`**              | 2026-04-27                   | **Non-blocking Raft Snapshot Store** (slow followers streaming snapshots no longer starve leader snapshotting; long reads cancel/retry snapshots cleanly); **Castagnoli CRC32** end-to-end verification; zstd snapshot compression (`-compress-snap-transport`); built-in `/console` web UI; `-on-disk-path` removed |
| `v10.2.0` – `v10.3.x`      | 2026-05 to 2026-09           | mTLS peer Common Name verification (`v10.2.0`); **OTLP metrics push** (`v10.3.0`); Go `1.27` (`v10.3.5`); CDC RBAC permission + `-cdc-as` (`v10.3.7`)                                                                                                                                                                |
| `v10.6.0` – `v10.8.1`      | 2026-10 to 2026-11           | `error_v2` numeric SQLite error codes + `POST /promote`/`/demote` (`v10.6.0`); **critical security hardening** (`v10.6.3`–`v10.6.4`, `v10.7.5`, `v10.8.0`–`v10.8.1`); 1 GB inter-node request cap (`v10.7.3`); S3 SSE & GCS CMEK auto-backups (`v10.7.0`)                                                            |
| **`v10.9.0` – `v10.10.2`** | **2026-12-08 to 2026-12-15** | **Deterministic SQLite execution without SQL rewriting**: per-write timestamp (`v10.9.0`), per-write random seed for `RANDOM()`/`RANDOMBLOB()`/`DEFAULT (RANDOM())` (`v10.10.0`), seeded max-rowid selection + SQLite `3.55.0` (`v10.10.1`), and **Raft-replicated `ANALYZE`** (`v10.10.2`)                          |

Source: [rqlite CHANGELOG](https://github.com/rqlite/rqlite/blob/master/CHANGELOG.md).

## Deep-Dive Mechanics & Hardening

### 1. Eliminating Raft State Divergence (`v10.9.0` – `v10.10.2`)

- Previously, `rqlite` handled non-deterministic SQLite functions (`RANDOM()`, `datetime('now')`) via fragile AST SQL rewriting, which missed schema defaults (`DEFAULT CURRENT_TIMESTAMP`, `DEFAULT (RANDOM())`), triggers, and parameterized statements.
- In December 2026 (`v10.9.0`–`v10.10.2`), `rqlite` upgraded its `go-sqlite3` fork (`v1.58` -> `v1.63.0`, SQLite `3.55.0`) to inject the Raft-recorded **timestamp** and **bytes-based random seed** directly into SQLite's C execution layer, seeded overflow row-ID allocation, and routed `ANALYZE` through the Raft log so query-plan stats cannot cause `INSERT ... SELECT` (without `ORDER BY`) divergence across nodes ([rqlite CHANGELOG](https://github.com/rqlite/rqlite/blob/master/CHANGELOG.md)).
- Additionally, `v10.4.0` (`PR #2831`) exits immediately on node-local SQLite errors rather than risking silent FSM divergence, and `v10.5.0` (`PR #2834`) hardened stale-read detection against blackholed `AppendEntries` RPCs.

### 2. Non-Blocking Snapshots, WAL Mode & Read Consistency

- Since `v8.0`, `rqlite` runs exclusively on disk in SQLite WAL mode with `synchronous=OFF` (safe because Raft's fsync'd log is the source of truth, yielding >=3x write speedup when introduced in `v7.20.4`, plus ~30% from WAL mode in `v7.21.1`—_maintainer-benchmarked figures_) ([rqlite CHANGELOG](https://github.com/rqlite/rqlite/blob/master/CHANGELOG.md)).
- `v10.0.0` decoupled Snapshot Store reads/streaming from leader snapshot creation and added Castagnoli CRC32 sidecar verification on startup, reaping, and restore.
- Supports tunable read consistency: `none` (local, optional freshness), `weak` (leader check), `strong` (through Raft log), `linearizable` (Raft §6.4 read-index), and `auto`.

### 3. Late-2026 Security Advisories (Upgrade Floor: `v10.8.1+` / `v10.10.2`)

Deployments must run **`v10.8.1` or newer** (ideally **`v10.10.2`**) due to five late-2026 security fixes ([rqlite CHANGELOG](https://github.com/rqlite/rqlite/blob/master/CHANGELOG.md)):

1. **`v10.6.0` (`PR #2956`)**: Misconfigured auth file could grant elevated permissions to a user without explicit permissions.
2. **`v10.6.4` (`PR #2980`, `#2981`)**: Critical—unauthorized user with Raft-port access could stream a database backup because rejected connections weren't closed before dispatch.
3. **`v10.7.5`**: Moderate auth issue with read-replica nodes.
4. **`v10.8.0` (`PR #3084`, `#3085`)**: Disabled HTTP `pprof` by default (now opt-in via `-http-pprof`) and stripped CLI flags from `/debug/vars`.
5. **`v10.8.1` (`PR #3091`)**: Blocked `ATTACH DATABASE` and `VACUUM INTO` so users with execute permission cannot read or create host files outside the database.

## Trade-Offs & Relevance to `developing-today/code`

- **Strengths**: Single Go binary, built-in `sqlite-vec` / `SQLean` extension loading in Docker images, zero-dependency Raft HA, S3/R2/GCS auto-backup/restore (`RequestChecksumCalculationWhenRequired` fixed in `v10.2.4` for S3-compatible stores), and native CDC HTTP streaming.
- **Limits**: Single-Raft-group write scaling (not horizontally sharded like CockroachDB/YugabyteDB), HTTP JSON API rather than PostgreSQL wire protocol, and no cross-statement interactive SQL transactions over separate HTTP calls (transactions must be batched in a single request).
- **Fit for `fleet` / Homelab**: Ideal for lightweight replicated control-plane metadata or service registries on Talos/NixOS where Postgres + CNPG is overkill and SQLite SQL + CDC is preferable to raw `etcd` KV. Compare in [rqlite `v10.10.2` CDC & Raft SQLite vs. Turso MVCC and `etcd` for Fleet & Homelab Control State (r1 Starter)](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md).

## Related Research

- **Companion `r1` Starter**: [`rqlite` `v10.10.2` CDC & Raft SQLite vs. Turso MVCC and `etcd` for Fleet & Homelab Control State (2026)](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md)
- **Existing Lane 4 Cross-Links**:
  - [Turso Database (formerly Limbo): Rust SQLite Rewrite, io_uring, MVCC & Sync (2025–2026)](../infra-and-databases/turso-database-formerly-limbo-rust-sqlite-rewrite-2025-2026-io-uring-mvcc-begin-concurrent-tantivy-fts-dbsp-and-sync-2026.md)
  - [CockroachDB 25.2–25.4 LTS & 26.1 (2025–2026)](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)
  - [DRBD 9.3.5, LINSTOR & LINBIT SDS (Nov 2026)](../infra-and-databases/drbd-935-linstor-and-linbit-sds-nov-2026-quorum-tiebreaker-handoff-nvme-of-gateways-and-drbd-reactor-ha-2026.md)
