# Turso `v0.8.4` / `v0.9.0-pre.9` & Turso Cloud: MVCC `BEGIN CONCURRENT`, Group Commit, Native AEAD Encryption, BYOK & Supabase Integration (Late 2026)

- **Slug**: `turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026`
- **Lane**: `databases-authz-infra` (`lane4-b067`, single-file additive patch, pinned Turso focus)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related**:
  - [Turso (`Limbo`) Rust SQLite & Cloudflare D1 Read Replication (2026)](./turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026.md)
  - [Turso Rust SQLite vs. Cloudflare D1 for `id` & `Launchpad` (Starter)](./turso-rust-sqlite-vs-cloudflare-d1-for-id-and-launchpad-starter.md)
  - [rqlite `v10.10.2` CDC & Raft SQLite vs. Turso MVCC & etcd for `Fleet` & Homelab Control State (2026)](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md)
  - [PowerSync (`2025`–`2026`): SQLite-First Sync Streams, OPFS, Rust Client & Encryption vs. Zero & ElectricSQL (2026)](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md)
  - [Cloudflare Durable Objects SQLite & R2 Iceberg Tiering (2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)

## Executive Summary

In H2 2026, **Turso** (the ground-up MIT-licensed Rust rewrite of SQLite, formerly Limbo) crossed three major architectural and organizational milestones: (1) **Turso joined Supabase** (with `libSQL` now receiving security fixes only while the Rust `tursodb` engine—plus a Postgres compatibility layer with RLS, PL/pgSQL triggers, and `pg_dump` for Supabase's planned lightweight "Supabase Spark"—becomes the primary engine), (2) **`v0.8` group commit** transformed Hekaton-style MVCC (`BEGIN CONCURRENT`) from a `157 s` `p99.9` fsync bottleneck in `v0.7` into a **`2.4 ms` `p99.9`** concurrent-write engine at 32 connections, and (3) **native Rust page-level AEAD encryption** (`--experimental-encryption`) and self-service **Turso Cloud BYOK** (Pro plan+, Feb 2026) enabled per-tenant cryptographic isolation with `0.5%`–`2.8%` mixed-workload overhead ([Turso GitHub Releases](https://github.com/tursodatabase/turso/releases), [Turso Group Commit](https://turso.tech/blog/turso-group-commit), [Encrypting SQLite Databases with Turso](https://turso.tech/blog/encrypting-sqlite-databases-with-turso), [CMU Database Group Seminar Notes](https://sparsenotes.com/posts/2026/11/turso-mvcc-sqlite-compatible-rdbms-mikael-francoeur/)).

As of late December 2026, **`v0.8.4`** (Nov 20, 2026) is the latest stable release—bringing `rustls 0.23.45` TLS 1.3 handshake hardening, `UPSERT DO UPDATE` before-image fixes, statement savepoints for rowid-changing `UPDATE`s, and FK `DELETE` rowid collection fixes—while **`v0.9.0-pre.9`** (Dec 2026) adds prebuilt **`turso_sqlite3`** C-API drop-in binaries alongside `turso_cli`, all signed with GitHub Artifact Attestations ([Turso GitHub Releases](https://github.com/tursodatabase/turso/releases)).

## Architecture & MVCC Internals

### 1. Hekaton-Style MVCC on the SQLite File Format

- **Mode switching & safety**: `PRAGMA journal_mode = 'mvcc'` flips the two version bytes in the SQLite file header so stock SQLite refuses to open an active MVCC file rather than misreading it; once a checkpoint completes, switching back to plain SQLite is a constant-time header flip ([CMU Database Group Seminar Notes](https://sparsenotes.com/posts/2026/11/turso-mvcc-sqlite-compatible-rdbms-mikael-francoeur/)).
- **In-memory `MVStore` & logical redo log**: Inspired by Microsoft's Hekaton paper (Larson et al., 2012), active transactions read a consistent snapshot and append private row versions into a lock-free `SkipMap<Rowid, Mutex<RowVersions>>` (`MVStore`). `MvccCursor` acts as a decorator stepping `MVStore` and the on-disk SQLite B-tree cursor together. On `COMMIT`, Turso validates against write-write conflicts (dropping isolation from **serializable to snapshot isolation**), appends **only changed rows and delete tombstones** (not 4 KB physical pages) to a separate logical redo log (`<db>-log`), leaves the SQLite `-wal` empty during normal operation, and runs incremental GC on the commit path ([Turso Group Commit](https://turso.tech/blog/turso-group-commit), [CMU Database Group Seminar Notes](https://sparsenotes.com/posts/2026/11/turso-mvcc-sqlite-compatible-rdbms-mikael-francoeur/)).
- **Checkpointing & crash recovery**: Triggered by default when `<db>-log` reaches **4 MB**, a checkpoint flushes live latest row versions into physical SQLite B-tree pages -> WAL (`fsync`) -> main DB (`fsync`), then clears `<db>-log`, truncates `-wal`, and clears `MVStore`. On restart, recovery truncates any interrupted WAL and replays `<db>-log` entries above `persistent_tx_ts_max`.
- **Async-first runtime & sync**: `step()` is non-blocking (returning a row, `I/O pending`, `lock-busy`, or `yield`), making the engine embeddable in async Rust runtimes, mobile apps, and agent sandboxes alongside Turso's push/pull sync protocol. CI validates SQLite compatibility by passing **95%–97%** of relevant SQLite TCL test files, differential fuzzing, and running stock SQLite `PRAGMA integrity_check` via `@cross-check-integrity`.

### 2. Group Commit (`v0.7` -> `v0.8`) & Benchmark Numbers

- **Why `v0.7` stalled**: Every `BEGIN CONCURRENT` commit held the commit lock across `pwrite` + `fsync`, forcing `N` concurrent commits to pay `N` sequential disk flushes.
- **How `v0.8` fixed it**: Committing transactions enqueue their log record for a monotonic ticket (no artificial timer). The first thread to acquire the commit lock leads the batch—writing all queued records in ticket order, executing **one shared `fsync`**, and advancing `durable_through` to wake parked waiters ([Turso Group Commit](https://turso.tech/blog/turso-group-commit)).
- **Vendor-published benchmarks** (1,000 tx/s Poisson open-loop latency, disjoint keys, pooled over 3 runs; plus 8-thread 1 ms compute throughput):

| Engine / Configuration                   | `p50`     | `p90`     | `p99`     | `p99.9` (Pooled) | `p99.9` (1 -> 32 Conns)       | `max`     |
| ---------------------------------------- | --------- | --------- | --------- | ---------------- | ----------------------------- | --------- |
| **Turso `v0.8` (MVCC + Group Commit)**   | `0.87 ms` | `1.33 ms` | `1.67 ms` | `5.85 ms`        | **`14 ms` -> `2.4 ms`**       | `46.3 ms` |
| **Turso `v0.7` (MVCC, no Group Commit)** | `6.67 s`  | `11.2 s`  | `12.8 s`  | `13.1 s`         | Up to **`157 s`** at 32 conns | `13.1 s`  |
| **SQLite (WAL, single writer)**          | `1.35 ms` | `5.37 ms` | `129 ms`  | `730 ms`         | **`73 ms` -> `1.2 s`**        | `2.53 s`  |

- On **8 threads with 1 ms compute per transaction**, Turso MVCC measured **`4x` faster** than SQLite (`16%` faster even with zero compute) ([Concurrent Writes in Practice](https://turso.tech/blog/concurrent-writes-in-practice)). Notably, `v0.8` tail latency **decreases** as concurrency rises because larger groups amortize the single leader `fsync`.

## Native AEAD Encryption & Turso Cloud BYOK

### 1. Local Turso Database vs. Turso Cloud BYOK

Turso separates encryption into two distinct operational models with different key encodings and audit maturity ([Encrypting SQLite Databases with Turso](https://turso.tech/blog/encrypting-sqlite-databases-with-turso), [SQLite Encryption in Production](https://turso.tech/blog/sqlite-encryption-in-production)):

| Dimension                           | Local Turso Database (MIT Rust Engine)                                                             | Turso Cloud BYOK (Hosted)                                                                                                                                   |
| ----------------------------------- | -------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Maturity / Audit**                | Requires `--experimental-encryption` (not yet formally third-party audited)                        | Production-ready; self-service on **Pro plan+** (since Feb 2026; SOC2 Type II volume encryption underneath)                                                 |
| **Key Format & Handling**           | **Hex-encoded** 256-bit key (`openssl rand -hex 32`); in memory for session                        | **Base64-encoded** 256-bit key (`openssl rand -base64 32`) via `remoteEncryptionKey`; in memory only during query processing, never written to disk or logs |
| **Supported Ciphers**               | `aegis256` / `aegis128l` (+ SIMD `x2`/`x4`), `aes256gcm` / `aes128gcm` (**no** `chacha20poly1305`) | `aegis256` / `aegis128l`, `aes256gcm` / `aes128gcm`, **`chacha20poly1305`** (RFC 8439, no-AES-NI targets)                                                   |
| **Encrypted Surface**               | Every DB page + WAL file (AEAD tags detect wrong key/tampering)                                    | DB pages + WAL; supports branching (must pass same key), PITR, and embedded replica sync                                                                    |
| **Overhead (AEGIS-256, 75/25 R/W)** | **`0.5%`–`2.8%` mixed**, `0.2%` (100K rows) to `5.5%` (15M rows) read, `9%`–`14%` write            | Comparable engine overhead absorbed by network RTT                                                                                                          |
| **In-Place Rekeying**               | **Not yet supported** (requires `.dump` -> new DB -> import with downtime)                         | **Not yet supported** (same export/reimport cycle)                                                                                                          |

- **Per-tenant cryptographic isolation**: Because Turso Cloud provisions per-tenant/per-agent databases cheaply (one client reportedly creates `90,000` databases/day), SaaS and agent platforms can assign one encrypted DB + unique KMS/secret-manager key per user—eliminating cross-tenant query bugs and shared-secret blast radius.

## Failure Modes, Trade-Offs & Evidence Boundaries

1. **MVCC memory & checkpoint ceilings**: `MVStore` currently stores **full row versions** (not deltas) with **no spill-to-disk**—large BLOBs stay inline in memory, and million-row `CREATE INDEX` builds hit the memory bound first. Checkpoints take a **global exclusive lock** for a few milliseconds (causing transient busy errors; fuzzy checkpointing is in progress), and **DDL (`CREATE INDEX`, etc.) cannot run inside `BEGIN CONCURRENT`** ([CMU Database Group Seminar Notes](https://sparsenotes.com/posts/2026/11/turso-mvcc-sqlite-compatible-rdbms-mikael-francoeur/), [Concurrent Writes in Practice](https://turso.tech/blog/concurrent-writes-in-practice)).
2. **Hot-row contention & snapshot isolation**: Workloads pounding the same few rows contend on per-row `Mutex<RowVersions>` locks and abort with write-write conflicts—stock SQLite WAL or sharded counters remain safer for hot-row updates. Applications assuming serializability must guard against write skew under snapshot isolation.
3. **Preview & compliance boundaries**: `BEGIN CONCURRENT` on Turso Cloud remains an **early preview** requiring dashboard opt-in plus `turso db create --tursodb` (not default `libSQL` DBs). Local `--experimental-encryption` lacks a formal third-party audit, and `aegis256` (`draft-irtf-cfrg-aegis-aead-18`) is not NIST-approved—use `aes256gcm` when HIPAA/PCI-DSS/SOC2 auditors require a NIST cipher.
4. **Key-format & rotation footguns**: Mixing hex (local) vs. base64 (Cloud) keys produces opaque errors, and lack of in-place rekeying means any key-rotation policy currently requires planned downtime or dual-write cutover.
5. **Evidence vs. speculation**: Release versions (`v0.8.4`, `v0.9.0-pre.9`), group-commit latency tables, AEGIS-256 overhead figures (`0.5%`–`2.8%`), MVCC internals (`SkipMap`, 4 MB checkpoint, 95%–97% TCL pass rate), and Supabase acquisition/Spark notes are verified directly from Turso's GitHub releases, engineering blog posts, and the Nov 21, 2026 CMU seminar summary. Real-world `turso_sqlite3` Android 16 KB page-size / Wasm bundle sizes and post-acquisition Supabase pricing/SLA changes are not yet documented in those sources and should be verified before production rollout.

## Concrete Relevance to Our Projects

- **`id` & `Launchpad` (Per-Tenant & Agent Sandboxes)**: Turso Cloud's per-tenant BYOK pattern (`aes256gcm` or `aegis256` + secret-manager keys per workspace) pairs naturally with `id`'s local-first identity model—giving each hosted workspace or agent an isolated encrypted SQLite file without shared-table row-level leak risk, while keeping an open SQLite-format exit ramp.
- **`Fleet` & `Super` Telemetry / Event Materialization**: Disjoint-key high-frequency ingestion (e.g., fleet status rollups, build cache telemetry) matches Turso `v0.8` MVCC + group commit's exact sweet spot (`2.4 ms` `p99.9` at 32 connections), whereas hot singleton lease rows should stay on regular transactions or `rqlite`/etcd.
- **Drop-In C-ABI Evaluation (`v0.9.0-pre.9` `turso_sqlite3`)**: The newly packaged `turso_sqlite3` prebuilt libraries (with GitHub Artifact Attestations) make it straightforward to benchmark Turso inside existing Rust/Zig/Android SQLite bindings without rewriting SQLite C-API callers—provided we keep local encryption out of regulated production until the third-party audit lands.

## Newly Queued Follow-Ups (`lane4-b068+`)

- `cloudflare-durable-objects-dec-2026-tracing-and-r2-dec-1-outage-postmortem-2026` (`r2` candidate — pinned Cloudflare focus: Dec 15 DO tracing change + Dec 1 R2 upload outage analysis).
- `gcp-spanner-dec-2026-default-transaction-controls-and-isolation-updates-2026` (`r2` candidate — pinned GCP focus: Dec 16, 2026 Spanner release notes).
- `turso-v09-ga-fuzzy-checkpointing-and-supabase-spark-postgres-compat-2027` (`r2` candidate — tracking `v0.9.0` GA, `turso_sqlite3`, fuzzy checkpointing, and in-place rekeying).

## Citations

- [tursodatabase/turso — GitHub Releases (`v0.8.4` Nov 20, 2026 & `v0.9.0-pre.9` Dec 2026)](https://github.com/tursodatabase/turso/releases)
- [Turso Blog — From `v0.7` to `v0.8`: How Group Commit Changed Turso's Tail Latency (Pere Diaz Bou, Sep 29, 2026)](https://turso.tech/blog/turso-group-commit)
- [Turso Blog — Concurrent Writes in Practice: Building High-Throughput Apps with Turso's MVCC (Jeff Olson, Aug 27, 2026)](https://turso.tech/blog/concurrent-writes-in-practice)
- [Turso Blog — SQLite Concurrent Writes Are Here: Early Preview on Turso Cloud (Aug 3, 2026)](https://turso.tech/blog/concurrent-writes-on-turso-cloud)
- [Turso Blog — Encrypting SQLite Databases with Turso: Local, Cloud, and BYOK (Jeff Olson, Sep 2, 2026)](https://turso.tech/blog/encrypting-sqlite-databases-with-turso)
- [Turso Blog — SQLite Encryption in Production: Key Management, Migration, and Real-World Use Cases (Sep 3, 2026)](https://turso.tech/blog/sqlite-encryption-in-production)
- [CMU Database Group Seminar Notes — Turso: Concurrent Writes on the SQLite File Format (Mikaël Francoeur, Nov 21, 2026)](https://sparsenotes.com/posts/2026/11/turso-mvcc-sqlite-compatible-rdbms-mikael-francoeur/)
