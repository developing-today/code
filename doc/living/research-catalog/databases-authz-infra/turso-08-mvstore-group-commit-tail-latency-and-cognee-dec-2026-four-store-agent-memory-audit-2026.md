# Turso `0.8` `MVStore` Group Commit & Cognee Dec 2026 4-Store Agent-Memory Audit

> **Status**: Living Research Reference (`Lane 4 — Databases, AuthZ & Infra`)
> **Verified**: 2026-12-24
> **Primary Targets**: `id`, `atlas`, `fleet`, `launchpad` (embedded local-first Rust SQLite storage, concurrent write scaling, file-boundary tenant/dataset isolation, and pre-1.0 operational guardrails)
> **Related Catalog Entries**:
>
> - [Turso `0.8.4` and Turso Cloud: MVCC `BEGIN CONCURRENT`, Native Encryption & BYOK (2026)](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md)
> - [Turso / Limbo Rust SQLite and Cloudflare D1 Read Replication (2026)](./turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026.md)
> - [Turso Rust SQLite vs. Cloudflare D1 for `id` and `launchpad` (Starter)](./turso-rust-sqlite-vs-cloudflare-d1-for-id-and-launchpad-starter.md)
> - [rqlite `v10` (`10.2`) CDC & Raft SQLite vs. Turso MVCC and etcd for `fleet` and Homelab Control State (2026)](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md)
> - [Kuzu Archival, LadybugDB vs. HelixDB & SlateDB Embedded Graph (2026)](./kuzu-archival-ladybugdb-vs-helixdb-slatedb-embedded-graph-2026.md)

## Executive Summary

Two primary engineering reports published by Turso and Cognee in late 2026 clarify both **why** Turso's Rust SQLite rewrite scales concurrent writes past stock SQLite and **where** its pre-`1.0` operational sharp edges sit in production workloads:

1. **Group Commit Fixed `v0.7`'s Tail-Latency Cliff (Sep 29, 2026)**: In Turso `0.7`, `BEGIN CONCURRENT` allowed parallel transactions in memory, yet **every transaction paid for its own `fsync`**, pushing `p99.9` tail latency to **157 seconds** at 32 connections—worse than stock SQLite. In **Turso `0.8`**, leader-driven **group commit** over the logical log collapsed `p99.9` latency at 32 connections to **2.4 ms** (vs. **1.2 s** for SQLite, `500x` lower) and raised 64-connection write throughput to **9,500 TPS** (vs. **1,370 TPS** for SQLite, `7x` higher) ([Turso 0.8 release](https://turso.tech/blog/turso-0.8.0); [Turso group commit deep dive](https://turso.tech/blog/turso-group-commit)).
2. **Cognee's 4-Store Production Audit (Dec 6, 2026)**: Running all four of Cognee's agent-memory stores (**relational, graph, vector, and session cache**) on Turso Database (`pyturso` `0.7.2` → `0.8.3` / `0.9`, one local file per dataset) exposed critical real-world constraints: **single-process file exclusivity** (`TursoDatabaseInUseError`), a **silent lost-update trap** caused by implicit driver `BEGIN` starting only at the first write statement after a prior `SELECT`, and the need for explicit `SELECT turso_version()` assertions so test suites cannot silently fall back to stock SQLite ([Cognee on Turso](https://turso.tech/blog/what-we-learned-running-cognees-agent-memory-on-turso)).

## 1. Architecture of Turso `0.8` `MVStore` & Leader Group Commit

Unlike stock SQLite's page-level WAL single-writer lock, Turso's MVCC path decouples in-memory row-version concurrency from durable page-file checkpoints ([Turso group commit](https://turso.tech/blog/turso-group-commit)):

| Component                         | Storage Layer                                 | Mechanism & Guarantees                                                                                                                                                                                                                                                            |
| :-------------------------------- | :-------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`MVStore`**                     | Memory (`SkipMap<Rowid, Mutex<RowVersions>>`) | Lock-free skip map of per-row version chains. Readers and writers never block one another while `Active`; superseded versions are garbage-collected after visibility drains.                                                                                                      |
| **Transaction Lifecycle**         | Memory (`Active → Preparing → Committed`)     | `Active` transactions read a snapshot and keep mutations private. At commit, `Preparing` validates whether another committed transaction modified the same rows (aborting on write-write conflict).                                                                               |
| **Logical Log**                   | Disk (append-only, replayed on restart)       | Records **only changed rows**, never full database pages. A `BEGIN CONCURRENT` transaction never writes pages directly; background/later checkpoints fold committed logical-log rows into the standard SQLite page file.                                                          |
| **Leader Group Commit (`0.8`)**   | Commit coordinator                            | `Preparing` transactions enqueue their log records and receive a ticket. One elected leader writes all queued transactions' rows to the logical log and issues a **single `fsync`**; parked followers wake and flip to `Committed` once the leader's `fsync` covers their ticket. |
| **MVCC Full-Text Search (`0.8`)** | Transactional FTS indexes                     | `0.8` added transactional FTS indexes compatible with `BEGIN CONCURRENT` (`#8425`), leaner index layouts (`#8085`), and write-path segment merging (`#8611`) so segments do not accumulate unboundedly ([Turso 0.8](https://turso.tech/blog/turso-0.8.0)).                        |

### Verified Benchmark Summary (Vendor-Published, Reproducible Open-Source Harness)

| Workload / Metric                  | Stock SQLite                                                      | Turso `0.7` (MVCC, no group commit)   | Turso `0.8` (MVCC + group commit)              | Source                                                                                                       |
| :--------------------------------- | :---------------------------------------------------------------- | :------------------------------------ | :--------------------------------------------- | :----------------------------------------------------------------------------------------------------------- |
| **Single-connection throughput**   | Faster than Turso (`~1,370 TPS` ceiling across connection counts) | —                                     | Overtakes SQLite starting at **2 connections** | [Turso 0.8](https://turso.tech/blog/turso-0.8.0)                                                             |
| **64-connection write throughput** | `~1,370 TPS` (flat)                                               | Did not scale due to per-tx `fsync`   | **`9,500 TPS`** (`~7x` SQLite)                 | [Turso 0.8](https://turso.tech/blog/turso-0.8.0)                                                             |
| **32-connection `p99.9` latency**  | `1.2 s` (retry sleep backoff)                                     | **`157 s`** (severe `fsync` queueing) | **`2.4 ms`** (`~500x` lower than SQLite)       | [Turso 0.8](https://turso.tech/blog/turso-0.8.0), [Group Commit](https://turso.tech/blog/turso-group-commit) |

_Note_: Figures above are Turso's published benchmark numbers (the benchmark harness is open-source for independent hardware verification). Single-writer workloads with 1 connection remain faster on stock SQLite.

## 2. Production Lessons from Cognee's 4-Store Agent-Memory Migration (Dec 6, 2026)

Cognee replaced its legacy stock-SQLite/libSQL adapter with a Turso-only local provider (`pyturso`) backing all four stores—relational, graph, vector, and session cache—with **one database file per dataset** ([Cognee on Turso](https://turso.tech/blog/what-we-learned-running-cognees-agent-memory-on-turso)):

1. **File-Boundary Dataset Isolation**: Giving each dataset its own graph file and vector file makes isolation and deletion trivial (a directory of files) and keeps independent backups straightforward—critical because Turso explicitly notes it is **pre-`1.0`** and recommends independent backups.
2. **Single-Process File Exclusivity**: Unlike stock SQLite WAL (where multiple OS processes can share a database file), Cognee enforces **one process per set of Turso files**, raising `TursoDatabaseInUseError` naming the contested file when another process holds it.
3. **Journal Mode Choice (`wal` vs. `mvcc`)**: Cognee defaults `TURSO_JOURNAL_MODE` to `wal` (production-ready SQLite semantics, single-writer lock) and makes `mvcc` opt-in for concurrent graph/vector writes with application-level conflict retries.
4. **Implicit-`BEGIN` Lost-Update Failure Mode**: Cognee uncovered a subtle read-modify-write hazard: when a driver opens an implicit `BEGIN` only on the **first write statement**, a preceding `SELECT` executes outside the transaction, allowing a concurrent commit between the `SELECT` and `UPDATE` to be silently overwritten. Any read-modify-write workflow under `BEGIN CONCURRENT` must start the transaction **explicitly before the first `SELECT`**.
5. **Engine-Identity Test Guard**: Every Cognee Turso test asserts `SELECT turso_version()` (a function absent in stock SQLite) so misconfigured CI environments can never pass accidentally against system SQLite.

## 3. Concrete Relevance to `developing-today/code` (`id`, `atlas`, `fleet`, `launchpad`)

1. **Adopt Explicit-`BEGIN` Rules & `SELECT turso_version()` Guards in Any Turso Integration**: If `id` or `atlas` adopts embedded Turso (`mvcc` mode) for concurrent local graph/index writes, enforce explicit `BEGIN CONCURRENT` prior to any read-modify-write `SELECT` in wrapper APIs (preventing silent lost updates) and assert `SELECT turso_version()` in integration tests.
2. **Match Journal Mode & Process Topology to Workload**:
   - **Single-writer / multi-process local CLI tools (`id` CLI + daemon sharing a file)**: Keep stock SQLite WAL (or route all writes through a single daemon process), because Turso's single-process file exclusivity (`TursoDatabaseInUseError`) and single-connection overhead make stock SQLite safer for multi-process file sharing today.
   - **Single-process multi-connection daemons (`fleet` / `atlas` embedded graph+vector+relational store)**: Turso `0.8+` `BEGIN CONCURRENT` with group commit (`2.4 ms` `p99.9` at 32 connections) + per-dataset file boundaries becomes compelling once `1.0` durability guarantees mature—paired with independent snapshot backups until `1.0`.
3. **Compare Against `rqlite v10` & Dedicated Embedded Graphs**: For multi-node Raft-replicated control state, prefer [rqlite `v10`](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md); for heavy analytical graph traversals in `atlas`, compare Cognee's Turso-file pattern against [LadybugDB / HelixDB](./kuzu-archival-ladybugdb-vs-helixdb-slatedb-embedded-graph-2026.md).

## 4. Verification & Sources

- [Turso Blog — Turso 0.8: Concurrent writes without SQLite's single-writer bottleneck (Sep 29, 2026)](https://turso.tech/blog/turso-0.8.0)
- [Turso Blog — From v0.7 to v0.8: How group commit changed Turso's tail latency (Sep 29, 2026)](https://turso.tech/blog/turso-group-commit)
- [Turso Blog — What we learned running Cognee's agent memory on Turso (Dec 6, 2026)](https://turso.tech/blog/what-we-learned-running-cognees-agent-memory-on-turso)
