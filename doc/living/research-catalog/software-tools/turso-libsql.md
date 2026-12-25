# Turso & libSQL

- **Status:** `Active Baseline`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#8805`, `#5468`, `#6581`, `#5690`–`#5693`, `#20785`
- **Related Entries:** [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md), [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md), [`graph-databases-neo4j-kuzu-helixdb.md`](graph-databases-neo4j-kuzu-helixdb.md), [`decentralized-databases-orbitdb-triplit-electric.md`](decentralized-databases-orbitdb-triplit-electric.md), [`foundationdb.md`](foundationdb.md), [`hrana-sqlite-wal.md`](../protocols-standards/hrana-sqlite-wal.md)
- **Tracking Issue(s):** `#8805`, `#5468`, `#6581`, `#5690`–`#5693`
- **Related Entries:** [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md), [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

libSQL is an open-source, Apache-2.0 fork of SQLite adding remote HTTP/WebSocket transport (Hrana), WAL replication, virtual WAL, and embedded replicas. Turso is the managed cloud service offering globally replicated libSQL databases with database-per-tenant patterns.

## 2. Architecture / Mechanics / Specification

- Single-writer primary with asynchronous read replicas and local embedded replicas.
- Hrana protocol multiplexes SQL pipelines over HTTP or WebSockets for edge runtimes.
- Supports standard SQLite pragmas, FTS5, and strict foreign keys.

## 3. State of the Art & Prior Art

Comparable to Cloudflare D1, LiteFS, rqlite, and Neon serverless Postgres. Strengths: sub-millisecond local reads via embedded replicas, clean SQLite file portability. Limits: single-writer throughput ceiling per database and free/starter storage quota management (`5 GB` plan cap referenced in census).

## 4. Related Entities for Recursive Discovery

- Hrana wire protocol
- SQLite WAL & checkpointing internals
- LiteFS / rqlite / dqlite

## Supplemental: Relevance to `developing-today/code`

- **Joint Architecture Doc**: [`doc/living/turso-cloudflare-integration.md`](../../turso-cloudflare-integration.md) ("ledger in Turso, edge on Cloudflare").
- **Active Production Dependency**: `fleet-queue` runs on Turso (`pkgs/fleet/crates/fleet-queue/src/turso_queue.rs`).
- **Actionable Recommendation**:
  1. Keep `fleet-queue` on production `libSQL` while tracking Turso Rust (`tursodatabase/turso`) GA readiness for future **MVCC (`BEGIN CONCURRENT`) + `io_uring` + native vector search** in `id-store` and `fleet-queue`.
  2. Add read-your-writes replication-index assertions wherever embedded replicas serve user-facing reads.
- **Known Environment Blocker**: `turso` CLI and `TURSO_API_TOKEN` / `TURSO_AUTH_TOKEN` / `LIBSQL_AUTH_TOKEN` remain unset in the producer VM, so live storage metering (`turso-atlas-v2-storage-meter-recheck`) and remote migrations stay logged `BLOCKED`.
- [`hrana-sqlite-wal.md`](../protocols-standards/hrana-sqlite-wal.md) — Hrana wire protocol and WAL frame streaming.
- [`foundationdb.md`](foundationdb.md) — Deterministic Simulation Testing (DST) methodology adopted by Turso's Rust rewrite.
- `sqlite-wal-checkpoint-internals` (queued) — WAL2, checkpoint starvation, and `BUSY_TIMEOUT` / `BEGIN IMMEDIATE` contention traps.
- `litefs-litestream-rqlite` (queued) — Self-hosted SQLite replication alternatives for bare-metal Fleet / Cozystack nodes.
- **Comparable Systems**: Cloudflare D1 (managed edge SQLite), LiteFS / Litestream (WAL streaming for SQLite), `rqlite` / `dqlite` (Raft-replicated SQLite), Neon (serverless Postgres), and `redb` (pure-Rust embedded KV).
- **Key Trade-Offs & Verified Failure Modes**:
  1. **Beta Compatibility Gaps (Verified — Turso Rust Rewrite)**: As of mid-2026, Turso Database (Limbo) is still **beta** (`COMPAT.md` tracks remaining SQLite dialect/pragma gaps); **production workloads should stay on SQLite or `libSQL` today** while piloting Turso Rust where MVCC/`io_uring`/vector search is specifically needed.
  2. **Single-Writer Ceiling & Quota Caps (`libSQL`, Verified)**: `libSQL` inherits SQLite's single-writer lock per DB and Turso Cloud's starter/free storage caps (`5 GB` cap noted in repo census).
  3. **Async Replication Staleness (Verified)**: Embedded replicas serve stale reads until WAL frames sync unless read-your-writes session tokens/bookmarks are enforced.

### 2.1 `libSQL` (Production Line)

- **Single-Writer Primary + Embedded Replicas**: All writes serialize on the primary (preserving SQLite's simple ACID semantics) while local embedded replicas pull WAL frames over Hrana, serving reads locally at ~5–100 µs.
- **Database-per-Tenant Architecture**: Turso Cloud multiplexes thousands of isolated small SQLite databases per tenant, eliminating cross-tenant lock contention and noisy-neighbor blast radius.
- **Hrana Protocol**: Multiplexes pipelined SQL statements over HTTP/2 or WebSockets so stateless edge runtimes (`cloudflare-workerd.md`) avoid TCP/TLS connection-pool exhaustion.

### 2.2 Turso Database / Limbo (Rust Rewrite — Verified 2026 State)

- **True Concurrent Writes (`BEGIN CONCURRENT` + MVCC)**: Each transaction operates on a consistent MVCC snapshot; non-overlapping writers commit concurrently and only conflicting row-level writes retry at commit time—lifting SQLite's historical single-writer bottleneck ([explainx.ai, Jun 2026](https://explainx.ai/blog/turso-database-sqlite-rust-rewrite-guide-2026)).
- **Native Async I/O (`io_uring`)**: Extends the `sqlite3_step` execution loop to be fully asynchronous from the ground up, using Linux **`io_uring`** for non-blocking disk I/O—ideal for async Rust (`tokio`) and serverless/edge workers.
- **Built-In Vector Search, FTS & CDC**: Ships native vector search, Change Data Capture (CDC), Full-Text Search, and an MCP server mode as first-class primitives rather than bolted-on C extensions.
- **Deterministic Simulation Testing (DST)**: Directly adopts FoundationDB-style DST ([`foundationdb.md`](foundationdb.md)), replaying deterministic fault injection, clock skew, and I/O errors to harden storage invariants before graduating out of beta.
- **Early Author Benchmark (Dec 2024)**: `SELECT * FROM users LIMIT 1` measured **506 ns** in Limbo vs **620 ns** in C SQLite (~20% faster on Apple M2; _author-reported micro-benchmark_).

### 2.3 Cross-Platform, Wasm & Android Implications

- **Wasm-First Rust Codebase**: Unlike C SQLite (which requires Emscripten cross-compilation and custom VFS shims), Turso's Rust rewrite compiles cleanly to `wasm32` alongside native Rust crates, npm, PyPI, Maven/Android, and NuGet bindings.
- **Edge Workers (`workerd`)**: `libSQL` over Hrana HTTP works cleanly from Cloudflare Workers today; native Rust Turso embedded mode fits Fleet Rust services and Android/desktop native apps.
  The **Turso** ecosystem encompasses two distinct but related open-source database engines plus a managed globally-replicated cloud platform:

1. **`libSQL`** (Apache-2.0, production-ready): An open-contribution C fork of SQLite adding remote HTTP/WebSocket transport (**Hrana**, [`hrana-sqlite-wal.md`](../protocols-standards/hrana-sqlite-wal.md)), WAL-based replication, virtual WAL, and **embedded replicas** (local SQLite files synced asynchronously from a remote primary for sub-millisecond local reads).
2. **Turso Database (formerly `Limbo`, `github.com/tursodatabase/turso`, MIT, Beta as of mid-2026)**: A ground-up **complete rewrite of SQLite in Rust** targeting full SQLite file-format, SQL-dialect, and C-API compatibility while removing SQLite's three structural ceilings—single-writer locking, synchronous blocking I/O, and C-only extension ergonomics ([Turso Limbo Announcement, Dec 2024](https://turso.tech/blog/introducing-limbo-a-complete-rewrite-of-sqlite-in-rust), [Turso Rust Rewrite Guide, Jun 2026](https://explainx.ai/blog/turso-database-sqlite-rust-rewrite-guide-2026)).

- **Status:** `Deep Research Complete`
- Joint pattern doc: [`doc/living/turso-cloudflare-integration.md`](../../turso-cloudflare-integration.md) ("ledger in Turso, edge on Cloudflare").
- `fleet-queue` runs on Turso (`pkgs/fleet/crates/fleet-queue/src/turso_queue.rs`).
- Current VM blocker: `turso` CLI and `TURSO_API_TOKEN`/`TURSO_AUTH_TOKEN`/`LIBSQL_AUTH_TOKEN` are unset, so live storage checks (`turso-atlas-v2-storage-meter-recheck`) and migrations are logged `BLOCKED` in the ledger.

# Turso, `libSQL` & Turso Database (Limbo Rust SQLite Rewrite)
