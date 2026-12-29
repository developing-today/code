# SpacetimeDB 2.0 to 2.19 & Spacetime Continuum (2026): In-Process Wasm/V8 Reducers, L4/L5/L6 Tiered Storage, Async IDC, Benchmark Scrutiny, and BSL 1.1 Split vs. Cloudflare Durable Objects, CockroachDB, and TigerBeetle

- **Status:** Living research reference (Lane 4 — Databases, AuthZ & Infra)
- **Last verified:** 2026-12-26
- **Scope:** Spacetime (formerly SpacetimeDB) `v2.0` (Feb–Mar 2026) through `v2.19` (Dec 2026), Spacetime Continuum (Oct 31, 2026: L4/L5/L6 tiered storage + async inter-database communication), Wasmtime 48.0.7 / V8 module runtimes, vendor vs. community benchmark evidence, BSL 1.1 + closed-source clustering split, and architectural fit for `developing-today/code` (`Fleet`, `Super`, `id`, `Launchpad`, `ROC Arcade`)
- **Tracking:** Refs #20785

## Executive Summary

**Spacetime** (formerly **SpacetimeDB**, by Clockwork Labs; `v2.0` launched Feb–Mar 2026, reaching `v2.19` by Dec 2026 with ~26K GitHub stars) collapses the web/game application server, ORM, cache, job scheduler, and real-time WebSocket sync layer into a single **single-threaded, strictly serializable relational database process** that executes developer modules (Rust, TypeScript, C#, C++) in-process via **Wasmtime 48.0.7 LTS** or **V8** ([Misconceptions About Spacetime](https://spacetimedb.com/blog/misconceptions-about-spacetime); [GitHub Releases](https://github.com/clockworklabs/SpacetimeDB/releases)).

In October 2026 (**Spacetime Continuum**, Oct 31, 2026), Clockwork Labs addressed its two largest historical architectural ceilings — RAM-only dataset size and single-database isolation — by shipping **L4/L5/L6 tiered storage** (RAM → NVMe disk → object storage using deterministic abort-and-restart anti-caching) and **asynchronous inter-database communication (Async IDC)** with outbox tables and 16-in-flight stream pipelining ([Ok, but does it scale?](https://spacetimedb.com/blog/how-does-spacetime-scale); [GitHub Releases](https://github.com/clockworklabs/SpacetimeDB/releases)).

**Recommendation for `developing-today/code`:**

- **Core Self-Hosted HA Infrastructure (`Fleet`, `Super`, `id` on Talos + LINSTOR):** **Do not adopt SpacetimeDB.** While `SpacetimeDB Standalone` is free for single-instance production self-hosting under **BSL 1.1** (converting to AGPL v3.0 with linking exception), **high-availability replication (Viewstamped Replication) and clusterized execution are closed-source and restricted to SpacetimeDB Cloud / Maincloud** ([Ok, but does it scale?](https://spacetimedb.com/blog/how-does-spacetime-scale); [clockworklabs/SpacetimeDB README](https://github.com/clockworklabs/spacetimedb)). Combined with no published Jepsen audit yet, it cannot replace open-source HA foundations (PostgreSQL/CloudNativePG, CockroachDB/YugabyteDB, Turso/rqlite, or TigerBeetle).
- **Real-Time Multiplayer & Actor-Per-Shard Pattern Reference (`ROC Arcade`, `Launchpad`):** **High architectural value.** SpacetimeDB's single-threaded actor-per-shard model, early-lock-release WAL pipelining, deterministic reducers, and incremental SQL subscriptions directly validate the same speed-of-light principles behind **Cloudflare Durable Objects SQLite** and **TigerBeetle** ("diagonal scaling"). For `ROC Arcade` multiplayer rooms where single-region/Maincloud or single-node room instances are acceptable, `SpacetimeDB Standalone` (`Apache-2.0` client SDKs) is worth a focused spike against Cloudflare Durable Objects.

## Architecture & Evolution (`v1.0` → `v2.19`)

### Co-Locating Compute & State (Eliminating the Server ↔ DB RTT)

Spacetime originated as the real-time backend for Clockwork Labs' MMORPG **BitCraft Online**, where an early Postgres + Kafka prototype could not meet contention and latency targets ([Ok, but does it scale?](https://spacetimedb.com/blog/how-does-spacetime-scale)). Its core design thesis is that traditional 3-tier stacks (HTTP server → ORM → remote database) are bottlenecked by network round trips (200 µs–2.5 ms RTT per query) and open-transaction lock-hold times:

- **Modules as First-Class Backends:** Developers upload a single compiled module defining relational **tables** (with B-tree / unique indexes), **reducers** (atomic, synchronous, deterministic write transactions), **procedures**, and **views** (derived read-only queries). Spacetime handles client WebSocket connections, JWT/OIDC identity derivation (`iss` + `sub`), incremental SQL subscription diffs, HTTP endpoints, scheduled reducers, and typed client SDK codegen ([Misconceptions About Spacetime](https://spacetimedb.com/blog/misconceptions-about-spacetime); [Unit Test Modules](https://spacetimedb.com/docs/how-to/unit-testing)).
- **Dual Embedded Runtimes:** Rust, C#, and C++ modules compile to WebAssembly and execute in **Wasmtime 48.0.7 LTS** (upgraded from Wasmtime 39 in late 2026, clearing 18 Dependabot alerts including 4 critical); TypeScript modules execute in **V8** with `--enforce-global-heap-limit` enforcing `ArrayBuffer` memory bounds ([GitHub Releases](https://github.com/clockworklabs/SpacetimeDB/releases)).
- **Single-Threaded Execution & Early Lock Release:** Early prototypes tested parallel MVCC execution, but Clockwork Labs reported spending over \$1M discovering that a single-threaded executor with a coarse lock outperformed parallel execution under contention due to cache locality and zero cross-core synchronization. Durability is preserved via a write-ahead commit log with **early lock release** / pipelined disk writes: by default (`confirmedReads(true)`), clients never observe state changes or receive write acknowledgements until the commit log entry is durable on disk (Standalone) or replicated to quorum (Cloud). Games that tolerate occasional crash rollback can opt out with `withConfirmedReads(false)` ([Let's talk benchmarks](https://spacetimedb.com/blog/benchmarking); [README](https://github.com/clockworklabs/spacetimedb)).
- **Immutable File Blobs & Testing (`v2.12+`):** Late-2026 releases added out-of-table immutable blob tracking (`FileId` identity vs. `FileRef` bearer download capability), `ModuleDef` migration scaffolding (`#5953`), and in-process unit-testing harnesses (`TestContext` / `createModuleTestHarness` / `ModuleTestContext` for Rust, TypeScript/Vitest, and C#/.NET 10) with deterministic clocks and `TestContext::fork()` fixtures ([Unit Test Modules](https://spacetimedb.com/docs/how-to/unit-testing); [GitHub Releases](https://github.com/clockworklabs/SpacetimeDB/releases)).

### Spacetime Continuum (Oct 31, 2026) & Six-Step Scaling Roadmap

Clockwork Labs decomposes horizontal scaling into three independent dimensions — **compute**, **storage**, and **networking** — and models each database as an independent single-threaded **actor** ([Ok, but does it scale?](https://spacetimedb.com/blog/how-does-spacetime-scale)):

| Step | Capability                               | Status (Dec 2026)          | Mechanism & Scope                                                                                                                                                                                                                                                      |
| ---- | ---------------------------------------- | -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1    | Replicated databases                     | **Shipped (Cloud only)**   | Pipelined Viewstamped Replication (5-node / quorum-3 in SpacetimeDB Cloud); maintains ~300k TPS throughput with higher per-client latency.                                                                                                                             |
| 2    | Async Inter-Database Communication (IDC) | **Shipped (Oct 31, 2026)** | Type-safe cross-DB reducer calls via outbox tables + `OnResult` callbacks; Rust, TS, C#, C++; pipelined up to 16 in-flight messages per stream (`#6674`).                                                                                                              |
| 3    | Tiered Storage (L4/L5/L6)                | **Shipped (Oct 31, 2026)** | Treats DRAM as L4 cache, NVMe as L5, Object Storage as L6; compatible with single-threaded execution via H-Store **anti-caching** (abort on cache miss without holding lock, fetch off-thread, deterministically re-execute) and Calvin/TigerBeetle-style prefetching. |
| 4    | Consistent Read Replicas                 | Planned                    | Fan-out for SQL subscriptions and point-in-time linearizable reads via leader-assigned log sequence offsets.                                                                                                                                                           |
| 5    | Sync IDC (Distributed Txns)              | Planned                    | TLA+ model-checked pipelined 2PC across databases; reintroduces MVCC strictly for cross-DB distributed transactions.                                                                                                                                                   |
| 6    | Intra-Database Partitioning              | Planned                    | Multiple independent single-threaded execution partitions inside one logical module/schema; zero overhead for single-partition transactions.                                                                                                                           |

## Benchmarks: Verified Numbers vs. Vendor Claims & Community Scrutiny

### Vendor Benchmark Results (`templates/keynote-2`, May 2026 Rerun)

Clockwork Labs published reproducible end-to-end banking-transfer benchmarks (`5 min` run after `30 s` warmup, TypeScript clients, `1× Intel 14900K` 24-vCPU box for colocated stacks, `5×` nodes for CockroachDB, cloud-hosted PlanetScale SN `PS-2560` and HA `M-15360` 192 vCPU) across uniform ($\alpha = 0$) and Zipf-contended ($\alpha = 1.5$) account distributions ([Let's talk benchmarks](https://spacetimedb.com/blog/benchmarking)):

| Backend Stack                            | $\alpha = 0$ TPS (Uncontended) | $\alpha = 1.5$ TPS (Contended) | $\alpha = 1.5$ p50 / p99 (ms) | Notes / Caveats                                                                 |
| ---------------------------------------- | ------------------------------ | ------------------------------ | ----------------------------- | ------------------------------------------------------------------------------- |
| **SpacetimeDB Standalone (TS/V8)**       | `279,025 ± 4,763`              | `303,920 ± 4,712`              | `7.39` / `11.7`               | 64 clients × 40-deep pipelining; Rust/Wasm module measured `265,541 ± 940` TPS. |
| **Node.js + SQLite (default)**           | `3,122 ± 81`                   | `3,188 ± 73`                   | `18.9` / `39.4`               | Flat under contention (single-writer); unbatched Drizzle calls.                 |
| **Bun + Postgres (colocated)**           | `10,730 ± 146`                 | `2,773 ± 61`                   | `7.85` / `13.2`               | 64 connections, Drizzle ORM, no stored procedures.                              |
| **Node.js + Supabase (colocated)**       | `7,362 ± 1,179`                | `2,534 ± 57`                   | `2.60` / `197`                | Default Postgres config on same host.                                           |
| **Node.js + PlanetScale (HA, 192 vCPU)** | `4,275 ± 135`                  | `248 ± 13`                     | `416` / `10,121`              | Remote cloud RTT + lock hold under contention; \$67,349/mo cluster.             |
| **Convex (self-hosted)**                 | `1,140 ± 118`                  | `127 ± 53`                     | `20.2` / `1,082`              | Default config; ~9× drop under contention.                                      |
| **Node.js + CockroachDB (5-node)**       | `4,253 ± 561`                  | Did not complete               | `990` / `9,695`               | Collapsed 36 s into $\alpha = 1.5$ hot-row contention run.                      |

### Critical Scrutiny & Counter-Evidence (What the Numbers Actually Prove)

Distinguishing **verified architectural facts** from **vendor framing**:

1. **The speedup is real, but architectural — not unique magic:** Community counter-benchmarks cited in Clockwork Labs' own May 2026 post showed that moving logic into **PostgreSQL stored procedures** (Johnathan Selstad) lifted Postgres to **32,000+ TPS** uncontended and **~8,000 TPS** contended, while adding **4,000-request WAL group-commit batching** to Node.js + SQLite (Tanay Karnik) achieved **163,075 durable TPS** ([Let's talk benchmarks](https://spacetimedb.com/blog/benchmarking)). SpacetimeDB's real advantage is making in-process execution and group-commit pipelining the _ergonomic default_ rather than requiring PL/pgSQL or custom RPC batchers.
2. **Early benchmark bugs were real:** The March 2026 launch benchmark used a Rust client for SpacetimeDB vs. TypeScript for competitors and contained a bug where SQLite `UPDATE` statements were never executed (both corrected in the May 2026 rerun).
3. **Single-node vs. replicated comparison:** The May 2026 public numbers measure **single-node `SpacetimeDB Standalone`** (unreplicated) because `SpacetimeDB Cloud` (Viewstamped Replication) is closed-source and not independently reproducible on user hardware.
4. **Tiered storage S3 economics caveat:** In Clockwork Labs' own L4/L5/L6 cost model (10 TB dataset, 1% hot set, 128 GB RAM + 4 TB NVMe + S3), tiered storage saves 2.8× vs. all-RAM (\$19K/mo vs. \$52K/mo), **but \$17K/mo of that \$19K/mo is S3 GET request fees** at continuous 273k TPS abort-and-restart throughput ([Ok, but does it scale?](https://spacetimedb.com/blog/how-does-spacetime-scale)). Cold-read workloads with poor locality can incur severe object-storage API bills unless backed by low-op-cost storage (e.g., Cloudflare R2 or local NVMe/LINSTOR).

## Failure Modes, Licensing & Trade-Offs

- **Open-Core / Closed-Source HA Wall:** `SpacetimeDB Standalone` is licensed under **BSL 1.1** (converting to AGPL v3.0 with linking exception after the change date) and is strictly single-node. Multi-node replication, failover, and symmetric cluster routing exist **only** in proprietary `SpacetimeDB Cloud` ([Ok, but does it scale?](https://spacetimedb.com/blog/how-does-spacetime-scale); [README](https://github.com/clockworklabs/spacetimedb)). Client SDK crates were moved to **Apache 2.0** (`#6664`), which protects client apps but does not solve self-hosted server HA.
- **No Jepsen Audit Yet:** Tyler Cloutier explicitly acknowledged in May 2026 that SpacetimeDB has not yet undergone an independent Jepsen verification of its durability, early-lock-release WAL buffering, or Viewstamped Replication failover paths ([Let's talk benchmarks](https://spacetimedb.com/blog/benchmarking)).
- **Reducer Determinism & I/O Boundary:** Reducers cannot perform arbitrary network/disk I/O, read wall clocks, or call non-deterministic RNGs (necessary for deterministic replay and anti-caching abort-and-restart). External side effects require procedures, HTTP hooks, or Async IDC outbox choreography.
- **No Native Local-First / Offline-First Mobile Sync:** Unlike **Rocicorp Zero**, **PowerSync**, **ElectricSQL**, or **Turso**, SpacetimeDB is server-authoritative over live WebSockets; clients hold an in-memory subscription cache rather than a full offline-writable embedded SQLite/CRDT store. Android/Kotlin and Swift client SDKs remain on the roadmap rather than mature first-class targets alongside TypeScript, Rust, C#, and Unreal ([Why You Should Choose Convex Over SpacetimeDB](https://spacetimedb.com/blog/why-you-should-choose-convex)).

## Comparison Against Lane 4 Catalog Databases

| Dimension                   | **SpacetimeDB `v2.19`**                                | **Cloudflare Durable Objects (SQLite)**        | **TigerBeetle**                           | **CockroachDB `v26.4`**                    | **Rocicorp Zero `v1.0`**                |
| --------------------------- | ------------------------------------------------------ | ---------------------------------------------- | ----------------------------------------- | ------------------------------------------ | --------------------------------------- |
| **Core Model**              | Single-threaded actor DB + in-process Wasm/V8 reducers | Single-threaded actor + embedded SQLite per DO | Single-threaded Zig financial OLTP ledger | Multi-range Raft distributed SQL           | Reactive SQL sync (`ZQL`) over Postgres |
| **Self-Hosted HA**          | **No** (clustering is closed-source Cloud only)        | No (Cloudflare managed edge)                   | **Yes** (Apache 2.0, VRR 3/6-node)        | Yes (source-available / enterprise)        | Yes (self-hosted `zero-cache` + PG)     |
| **License**                 | BSL 1.1 → AGPL-3.0+linking (Client SDKs Apache 2.0)    | Proprietary SaaS                               | Apache 2.0                                | Closed-source repo (Sep 2026)              | Apache 2.0                              |
| **Contended Hot-Row TPS**   | ~300k TPS (single-node, pipelined)                     | High per-DO; horizontally sharded by DO ID     | 1M+ TPS batched transfers                 | Collapses under hot-row contention         | Bounded by Postgres primary             |
| **Offline / Android Story** | Server-authoritative WS cache; Kotlin/Swift planned    | Edge-only; client brings own local store       | Server-only ledger                        | Server-only SQL                            | Client-side ZQL cache + mutators        |
| **Best Fit in Our Stack**   | `ROC Arcade` multiplayer spike / design reference      | `Launchpad` & `Fleet` edge actor state         | High-contention accounting / ledger       | Multi-region SQL (subject to license exit) | Reactive Postgres web/app sync          |

## Concrete Relevance to `developing-today/code`

1. **`Fleet`, `Super`, & Homelab (Talos + LINSTOR):** Do **not** adopt SpacetimeDB as a core control-plane or multi-tenant OLTP store. The closed-source clustering split breaks self-hosted HA requirements on our Threadripper/Talos cluster, where **CloudNativePG**, **rqlite**, **Turso**, or **TigerBeetle** provide inspectable, reproducible failover.
2. **`ROC Arcade` (Multiplayer & Lobby State):** Worth evaluating `SpacetimeDB Standalone` (Rust Wasm module + TypeScript/Rust client SDKs under Apache 2.0) against **Cloudflare Durable Objects SQLite** for authoritative real-time game rooms where single-node/per-room durability and automatic WebSocket delta subscriptions eliminate custom netcode plumbing.
3. **Architecture Transfer to `id` and `Launchpad`:** SpacetimeDB's Continuum architecture reinforces two design rules we should apply across our own Rust/Cloudflare services: (a) keep hot-contention state inside single-writer actors (e.g., per-tenant Durable Objects or partitioned Rust services) rather than paying distributed 2PC on every write, and (b) use outbox-table **Async IDC** patterns across shard boundaries before reaching for synchronous distributed transactions.

## Related Research in This Catalog

- [Cloudflare Durable Objects SQLite & R2 Iceberg (2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [TigerBeetle: VRR, VOPR Deterministic Simulation Testing & Zig OLTP (2026)](./tigerbeetle-vrr-vopr-dst-zig-oltp-2026.md)
- [CockroachDB & Pebble (Sep 2026): Closed-Source Repo Transition, v26.2.15 LTS, v26.4.3 & Exit-Path Audit](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md)
- [Rocicorp Zero v1.0 (June 2026): ZQL, zero-cache, Server-Authoritative Mutators & Postgres Sync vs. ElectricSQL/PowerSync](./rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md)
- [Turso 0.8.4 & Turso Cloud: MVCC `BEGIN CONCURRENT`, Native Encryption & BYOK (2026)](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md)
- [rqlite v10.10.2 CDC & Raft SQLite vs. Turso MVCC and etcd for Fleet & Homelab Control State (2026)](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md)

## Sources

- Tyler Cloutier, _Ok, but does it scale?_, Spacetime Blog (September 3, 2026): https://spacetimedb.com/blog/how-does-spacetime-scale
- Tyler Cloutier, _Let's talk benchmarks_, Spacetime Blog (May 14, 2026): https://spacetimedb.com/blog/benchmarking
- Tyler Cloutier, _Misconceptions About Spacetime_, Spacetime Blog (November 20, 2026): https://spacetimedb.com/blog/misconceptions-about-spacetime
- Tyler Cloutier, _Why You Should Choose Convex Over SpacetimeDB_, Spacetime Blog (March 2, 2026): https://spacetimedb.com/blog/why-you-should-choose-convex
- Clockwork Labs, _SpacetimeDB GitHub Repository & Release Notes_ (`v2.x` – `v2.19`, 2026): https://github.com/clockworklabs/spacetimedb and https://github.com/clockworklabs/SpacetimeDB/releases
- SpacetimeDB Documentation, _Unit Test Modules_ (`v2.12+`): https://spacetimedb.com/docs/how-to/unit-testing
