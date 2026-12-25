---
created: 2026-12-20
last-modified: 2026-12-20
revision: 2
---

# Hrana, SQLite WAL Replication & Row-Level MVCC Concurrent Writes

- **Slug:** `hrana-sqlite-wal`
- **Category:** `protocol-standard`
- **Lane:** `lane-4-databases-authz-infra`
- **Status:** `Deep Research Complete`
- **Last Researched At:** `2026-12-20`
- **Next Refresh At:** `2027-03-20`
- **Tracking Issue(s):** `#20785`, `#28666`, `#28659`, `#27686`, `#28444`, `#8805`
- **Related Entries:** [`turso-libsql.md`](../software-tools/turso-libsql.md), [`cloudflare-workerd.md`](../software-tools/cloudflare-workerd.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md), [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md)

## 1. Overview

**Hrana** is the lightweight wire protocol created for libSQL/Turso to execute SQLite queries, interactive transactions, and batched pipelines over WebSockets and HTTP/2+—replacing chatty PostgreSQL/MySQL TCP wire protocols on serverless and edge runtimes like Cloudflare Workers. Paired with **Write-Ahead Logging (WAL)** frame replication, it powers **Embedded Replicas** (sub-millisecond local reads with asynchronous write forwarding to a primary).

On **August 3, 2026**, Turso Cloud introduced an early preview of **SQLite Concurrent Writes (`BEGIN CONCURRENT`)** powered by Turso's ground-up Rust SQLite rewrite (`tursodb`), replacing SQLite's historic single-writer lock with **row-level MVCC** over SQLite B-tree storage.

## 2. Protocol & Storage Mechanics

### Hrana Wire Protocol (HTTP Pipeline & WebSocket)

- **Stream Multiplexing & Pipelining:** Clients send batches of parameterized SQL statements (and optional interactive transaction handles) in a single HTTP POST or persistent WebSocket frame, amortizing edge-to-primary RTT.
- **Serverless Fit:** Unlike raw TCP database drivers that require connection pools (PgBouncer/Hyperdrive), Hrana over HTTP works natively inside isolate runtimes (`workerd`, Deno, browsers) with zero long-lived socket state.

### WAL Frame Replication vs. Embedded Replicas

- **Single-Writer WAL Semantics:** In classic SQLite/libSQL, committed pages append sequentially as frames to a WAL file. Readers take a lock-free snapshot at a specific WAL frame index while a single writer appends new frames.
- **Logical/Frame Streaming:** The primary streams committed WAL frames (or LTX/WAL segments) to follower replicas and embedded client replicas. Local reads execute in microseconds against the local SQLite file, while writes forward over Hrana to the primary and sync back (read-your-own-writes via returned replication index).

### 2026 Breakthrough: Row-Level MVCC Concurrent Writes (`BEGIN CONCURRENT`)

| Concurrency Model                             | Lock Granularity                       | False Conflicts (Unrelated Rows on Same Page)                                  | Behavior on Conflict                                    |
| :-------------------------------------------- | :------------------------------------- | :----------------------------------------------------------------------------- | :------------------------------------------------------ |
| **Classic SQLite WAL (`BEGIN`)**              | Database-wide single writer            | N/A (all concurrent writers serialized)                                        | Immediate `SQLITE_BUSY` / backoff-retry queue           |
| **Upstream SQLite `BEGIN CONCURRENT` Branch** | **Page-level** optimistic validation   | Yes — two writers touching distinct rows on the same 4 KB B-tree page conflict | Commit-time rollback & retry                            |
| **Turso Rust Engine (`--tursodb`, Aug 2026)** | **Row-level MVCC** over B-tree storage | **Eliminated** — unrelated rows sharing a page commit concurrently             | Only genuine same-row write conflicts roll back & retry |

- **API Activation:** Enabled via `turso db create --tursodb <name>` and `BEGIN CONCURRENT` (TypeScript `@tursodatabase/serverless` `conn.transactionAsync` `.concurrent` variant, or Rust `conn.set_transaction_behavior(TransactionBehavior::Concurrent)`).

## 3. Design Trade-Offs & Failure Modes

- **WAL Checkpoint Starvation:** Long-running read transactions pin an older WAL frame index, preventing checkpointing back into the main database file and causing unbounded WAL growth and read-amplification.
- **Replication Lag & Split-Brain Fencing:** Asynchronous WAL streaming guarantees eventual consistency on followers unless the client explicitly passes a minimum replication frame index; primary lease fencing is mandatory to prevent divergent WAL forks.
- **MVCC Retry Semantics:** Even with row-level MVCC eliminating lock contention at transaction start, hot-row contention (e.g., global counter rows) still triggers optimistic rollback; applications using `BEGIN CONCURRENT` must wrap writes in idempotent retry loops.
- **Cloudflare D1 vs. Turso Embedded Replicas:** Cloudflare D1/Durable Object SQLite colocates compute with single-region storage inside Cloudflare's network, whereas Hrana + embedded replicas excel when compute runs on user devices, multi-region VPS nodes, or homelab/Fleet clusters needing `<1 ms` local reads.

## 4. Concrete Relevance to `developing-today/code`

- **`pkgs/d1-gateway/` & `pkgs/id/hosted-worker/`:** Maintaining Hrana wire compatibility lets `pkgs/d1-gateway/` expose a uniform libSQL/Turso client surface over Cloudflare D1 (`daf46d3c-3961-4ed7-8318-cf0bec6d2294`) while preserving a clean migration path to Turso Cloud `--tursodb` when `#8805` (currently blocked on `turso` CLI/tokens) unblocks.
- **Write-Heavy Super Rooms & Multi-Tenant Tenancy:** Row-level `BEGIN CONCURRENT` directly removes the `SQLITE_BUSY` bottleneck for concurrent room/user metadata writes that previously forced application-level write serialization queues.
- **Offline Sync Boundary:** Pair Hrana WAL frame indices with [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md) and [CRDTs vs. Operational Transform](../topics-concepts/crdts-vs-operational-transform.md) so document edits merge at the application layer while metadata stays strongly transactional.

## 5. Primary Sources

- Turso Blog, _SQLite Concurrent Writes Are Here: Early Preview on Turso Cloud_ (2026-08-03): https://turso.tech/blog/concurrent-writes-on-turso-cloud
- DEV Community, _Distributed SQLite: Why LibSQL and Turso are the New Standard in 2026_ (2026-01-31): https://dev.to/dataformathub/distributed-sqlite-why-libsql-and-turso-are-the-new-standard-in-2026-58fk
- Related catalog entries: [Turso & libSQL](../software-tools/turso-libsql.md), [Cloudflare `workerd`](../software-tools/cloudflare-workerd.md), [Declarative Cloudflare & Turso Deploy](../crosscutting/declarative-cf-turso-deploy.md)

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1.
- r2 (2026-12-20): Upgraded to `Deep Research Complete` in Lane 4 Batch 003 with August 2026 Turso Cloud row-level MVCC `BEGIN CONCURRENT` mechanics, Hrana HTTP/WS pipelining trade-offs, and `pkgs/d1-gateway` / `#8805` integration analysis.
