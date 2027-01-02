# CozoDB Dormancy & 2026 MPL-2.0 Forks (`mnestic` and `retia`): Embeddable Datalog Relational-Graph-Vector Engine, HNSW, Time Travel, RocksDB/SQLite/TiKV Backends, and Positioning vs. `LadybugDB`, `HelixDB`, `SurrealDB`, and `TerminusDB` for `atlas`, `id`, and `fleet`

- **Catalog lane:** Lane 4 — Databases, AuthZ & Infra
- **Status:** Living research brief (2026-Q4 baseline, verified 2027-01-01)
- **Primary sources:**
  - [CozoDB GitHub Repository (`cozodb/cozo`, MPL-2.0)](https://github.com/cozodb/cozo) & [Cozo Database Manual 0.7](https://docs.cozodb.org/_/downloads/en/dev/pdf/)
  - [`mnestic` Documentation — Why `mnestic` (2026 CozoDB Hard Fork)](https://www.mnesticdb.com/docs/why-mnestic)
  - [`retia` GitHub Repository (`fluminis-scientiae-oraculum/retia`, Rust-Only CozoDB Fork)](https://github.com/fluminis-scientiae-oraculum/retia)
  - [CozoDB vs. Kùzu Embedded Graph Database Comparison (2026)](https://faun.dev/toolbox/cozodb-vs-kuzu/)
  - [Datalog vs. SQL for SSSOM Chain Rules — CozoDB Evaluation (May 2026)](https://crosswalker.io/agent-context/zz-research/2026-05-02-challenge-12-deliverable-a-datalog-vs-sql/)

## 1. Executive Summary

**CozoDB** (`cozodb/cozo`, MPL-2.0) pioneered a distinctive embedded database niche: a single Rust transactional engine uniting **Datalog (`CozoScript`) recursive graph queries**, **HNSW vector search**, **MinHash-LSH near-duplicate search**, **full-text search**, and **per-relation time travel** over pluggable ordered key-value backends (`Memory`, `SQLite`, `RocksDB`, `Sled`, `TiKV`). It compiles to WebAssembly for browser execution and exposes bindings across Python, Node.js, Java/JVM, Swift, C, and mobile targets.

By 2026, however, the embedded graph landscape underwent a double stewardship shock: **Kùzu** was archived in October 2025 after its team was acqui-hired (spawning community successor **LadybugDB**), while upstream **`cozodb/cozo`** has been effectively dormant since its last tagged release (`v0.7.6`, 2023) and final commit on `main` (`2024-12-04`). In response, two MPL-2.0 hard forks emerged in 2026:

1. **`mnestic`:** A drop-in continuation preserving the `cozo` library name and CozoScript syntax, shipping ~30 unreleased post-`v0.7.6` upstream commits (including a silent-wrong-answer fix) plus **cached graph projections, interruptible queries with resource budgets, provenance semirings, skyline aggregates, non-blocking HNSW builds, planner fixes (equality pushdown, join reorder, factorized counting), corruption-repair primitives, and ULIDs**, gated by CI with a planner regression suite.
2. **`retia`:** A stripped-down, **Rust-only** MPL-2.0 fork (`fluminis-scientiae-oraculum/retia`) that removes all non-Rust language bindings (`cozo-lib-c`, `java`, `nodejs`, `python`, `swift`) and switches RocksDB to the lighter `crates.io` `rocksdb` crate via Cargo features (`storage-sqlite`, `storage-rocksdb`).

For `developing-today/code` (`atlas`, `id`, `fleet`, and local-first AI agent memory), `mnestic` revives Datalog+HNSW as a credible embedded contender alongside **LadybugDB**, **HelixDB**, **SurrealDB 4.x**, and **TerminusDB 12.x**, while **CozoScript's non-standard dialect** and **opaque KV-encoded SQLite files** remain key portability trade-offs.

## 2. Architecture, Query Model, and Storage Backends

### Three-Layer Architecture & Memcomparable KV Encoding

CozoDB separates into three strictly stacked layers:

1. **Language / environment wrapper:** Rust API, HTTP client-server mode, WebAssembly browser build, or FFI bindings (C, Python, Node.js, Java, Swift).
2. **Query engine:** CozoScript parser/compiler, Datalog semi-naive evaluator with stratified negation and recursion, transaction manager, and built-in **fixed rules** (graph algorithms such as `ShortestPathDijkstra`, PageRank, Louvain, Yen's k-shortest paths, plus HNSW, MinHash-LSH, and FTS operators).
3. **Pluggable ordered KV storage trait:** Requires binary key-value storage with lexicographic range scans, using a **memcomparable key encoding** so logical relation order matches byte sort order.

### Backend Trade-offs & Portability Gotcha

- **`SQLite` (`storage-sqlite`):** Easy to compile, low resource footprint, modest write concurrency, and serves as CozoDB's **canonical portable backup/exchange format** across backends. **Critical caveat:** CozoDB stores encoded binary KV rows inside SQLite, so the `.db` file **cannot be queried directly with standard SQL tools**—reads must go through CozoDB's decoder.
- **`RocksDB` (`storage-rocksdb`):** High local throughput and concurrency; vendor benchmarks report a 2-hop traversal on `31M` edges completing in `< 1 ms` and PageRank over `32M` edges in `~30 s`. However, misconfigured RocksDB options can corrupt a database (requiring starting from a known-good `OPTIONS` file).
- **`TiKV`:** Distributed transactional KV backend for multi-node deployments (available in upstream CozoDB; dropped in `retia`).
- **`Memory` / `Sled`:** Non-persistent in-memory engine (also powering the in-browser Wasm runtime) and legacy `Sled` backend.

### Disk-Backed HNSW & Time Travel

Unlike standalone vector engines that keep entire HNSW graphs pinned in RAM, CozoDB persists **HNSW indexes on disk as regular relations**, allocating memory only during query execution and releasing it immediately via Rust RAII—making it unusually friendly to memory-constrained edge/mobile hosts. Per-relation **time travel** (introduced in `v0.4`) enables historical graph queries and audit trails without external event-sourcing glue.

## 3. 2026 Stewardship Split: Upstream CozoDB vs. `mnestic` vs. `retia`

| Variant                    | License & Scope                       | Maintenance Status (2026)                                                                | Key Additions / Trade-offs                                                                                                                                                                                                                    |
| -------------------------- | ------------------------------------- | ---------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Upstream `cozodb/cozo`** | MPL-2.0 (Rust + 9 bindings + Wasm)    | Dormant (`v0.7.6` in 2023; last commit `2024-12-04`; ~30 post-`v0.7.6` fixes unreleased) | Pre-1.0 (no stability guarantee); do not start new production services on unpatched `v0.7.6`.                                                                                                                                                 |
| **`mnestic`**              | MPL-2.0 (drop-in `cozo` continuation) | Active 2026 hard fork; CI gates RocksDB build, clippy, and planner regression suite      | Ships ~30 unreleased upstream fixes (including silent-wrong-answer fix) + cached graph projections, interruptible budgeted queries, provenance semirings, non-blocking HNSW builds, planner pushdown/reorder fixes, corruption repair, ULIDs. |
| **`retia`**                | MPL-2.0 (Rust-only fork of `v0.7.x`)  | Pre-1.0 niche fork (`fluminis-scientiae-oraculum`)                                       | Slimmer Rust-only Cargo build (`crates.io` `rocksdb` + `sqlite`); drops TiKV and all non-Rust bindings; explicitly advises non-Rust/general users to look elsewhere.                                                                          |

## 4. Positioning Against Sibling Graph & Datalog Engines in `developing-today/code`

| Engine                                                                                                                                                                                                                                          | Query Language           | Storage & Deployment                                         | Key Strength vs. CozoDB / `mnestic`                                                                                                                       |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------ | ------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **CozoDB / `mnestic`**                                                                                                                                                                                                                          | **CozoScript (Datalog)** | Embedded Rust (`SQLite`/`RocksDB`/`Memory` Wasm) or server   | Unified recursive Datalog + disk-backed HNSW + time travel + provenance semirings (`mnestic`). Trade-off: non-standard query dialect & opaque KV storage. |
| **`LadybugDB` / `HelixDB`** (`[Kùzu Archival: LadybugDB vs. HelixDB](./kuzu-archival-ladybugdb-vs-helixdb-slatedb-embedded-graph-2026.md)`, `[LadybugDB & FalkorDB 6.2](./ladybugdb-kuzu-successor-and-falkordb-62-rust-valkey-graph-2026.md)`) | Cypher / GraphQL-like    | Columnar embedded C++/Rust + Wasm                            | Standard **Cypher** portability and vectorized columnar scans; stronger analytics ecosystem, weaker recursive Datalog/provenance expressiveness.          |
| **`SurrealDB 4.1.x`** (`[SurrealDB 4.1.0–4.1.5](./surrealdb-410-to-415-dec-2026-cheapest-route-graph-1bit-vectors-surrealds-failover-auth-live-query-and-wasmtime-48012-2026.md)`)                                                              | SurrealQL / ISO GQL      | Embedded or distributed (`SurrealKV`/TiKV) + Wasm extensions | Multi-model document+graph+1-bit vectors + live queries + built-in auth; heavier footprint and higher operational surface than `mnestic`.                 |
| **`TerminusDB 12.1`** (`[TerminusDB 12.0–12.1](./terminusdb-12-to-121-dec-2026-git-versioned-knowledge-graph-rust-succinct-store-woql-datalog-graphql-subscriptions-mcp-and-vs-xtdb-dolt-oxigraph-for-atlas-and-fleet-2026.md)`)                | WOQL (Datalog) + GraphQL | Git-style branchable succinct Rust store (server)            | True Git-like branching/diffing/merging for knowledge graphs; server-oriented rather than single-process embeddable.                                      |
| **`Oxigraph 0.5.13`** (`[Oxigraph 0.5.13](./oxigraph-0513-rust-rdf-12-sparql-12-graph-db-rocksdb-and-wasm-2026.md)`)                                                                                                                            | SPARQL 1.2 (RDF 1.2)     | Embedded Rust (`RocksDB` + Wasm)                             | Standards-compliant RDF/SPARQL interoperability; no built-in HNSW vector search or Datalog fixed-rule graph algorithms.                                   |
| **`Eclipse Biscuit v6`** (`[Eclipse Biscuit Auth v6](./eclipse-biscuit-auth-v6-2025-2026-datalog-capability-tokens-third-party-blocks-wasm-android-and-vs-spicedb-openfga-cedar-for-id-launchpad-and-fleet-2026.md)`)                           | Datalog (AuthZ tokens)   | Offline Rust/Wasm/Android capability evaluation              | Purpose-built for offline AuthZ attenuation (not a persistent graph/vector store), though Datalog mental models transfer cleanly.                         |

## 5. Concrete Relevance & Actionable Recommendations for `atlas`, `id`, and `fleet`

1. **Treat upstream `cozodb/cozo` `v0.7.6` as archived-in-practice:** If `atlas` or local-first agent memory prototypes evaluate CozoDB's Datalog + HNSW model, target **`mnestic`** (for its silent-wrong-answer fix, interruptible query budgets, non-blocking HNSW builds, and planner regression suite) rather than stale `v0.7.6`.
2. **Use `mnestic` where recursive Datalog + provenance + local HNSW genuinely matter:** For agent memory graphs, dependency/entitlement closure queries, or local-first Wasm/Rust tools needing hybrid vector + multi-hop traversal in one process without a server, `mnestic` is uniquely compact.
3. **Prefer `LadybugDB` or `Oxigraph` when query portability is non-negotiable:** Because CozoScript is a proprietary Datalog dialect and its SQLite backend is an opaque binary KV store, avoid locking shared `atlas` schemas into CozoScript unless you control all readers or maintain an explicit export boundary.
4. **Watch the MPL-2.0 file-level copyleft boundary:** Upstream CozoDB, `mnestic`, and `retia` are all **MPL-2.0**—compatible with commercial/proprietary apps and static linking as long as modifications to MPL-licensed source files remain under MPL-2.0.
