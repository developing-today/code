---
slug: ladybugdb-kuzu-successor-surrealdb-3-to-4-and-falkordb-graph-databases-2026
title: "2026 Graph Databases: LadybugDB (MIT Kuzu Successor, Multi-Label + Zero-Copy DuckDB/Arrow), SurrealDB 3.0–4.1 (Rust + Wasm Plugins + Cloudflare Earth) & FalkorDB (GraphBLAS)"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - spanner-graph-algorithms-vs-ladybugdb-for-fleet-and-id.md
  - surrealdb-4-cloudflare-earth-and-wasm-plugins-evaluation.md
---

# 2026 Graph Databases: `LadybugDB` (MIT `Kuzu` Successor, Multi-Label + Zero-Copy DuckDB/Arrow), `SurrealDB 3.0`–`4.1` (Rust + Wasm Plugins + Cloudflare Earth) & `FalkorDB` (`GraphBLAS`)

## Summary

The 2026 graph database landscape diverged sharply across three architectures: **`LadybugDB`** (`v0.22.3`, Nov 2026, **MIT**—the active community successor after `Kuzu` was archived in Oct 2025, bringing multi-label nodes, subgraphs, and **zero-copy `DuckDB`/`Arrow`/`Parquet` attachment** to in-process columnar graphs); **`SurrealDB 3.0`–`4.1.2`** (Feb–Dec 18, 2026, **Rust**—multi-model graph + document + vector + **Wasm plugins inside `SurrealQL`** + **`SurrealDB Earth` serverless on Cloudflare**); and **`FalkorDB`** (**SSPL**, `GraphBLAS` sparse-matrix linear algebra over Redis/Bolt).

## Architecture & Evolution

- **`LadybugDB` (MIT `Kuzu` Successor, `v0.22.3`, Nov 2026)**:
  - Preserves Kuzu's _"DuckDB for graphs"_ embedded single-file design (Rust, Python, Node.js, Go, Swift, C/C++, and **WebAssembly** bindings; zero separate server).
  - Adds three major post-fork breakthroughs (Mar–May 2026): **multiple labels per node** (`:Person:Employee:Manager`), **zero-copy external `DuckDB`/`Arrow`/`Parquet` attachment**, and **true isolated subgraphs** (`CREATE GRAPH` / `USE`).
- **`SurrealDB 3.0` (Feb 17, 2026) -> `4.0`/`4.1.2` (Nov–Dec 18, 2026)**:
  - Pure-Rust multi-model engine adding a **streaming query planner**, **Rust-to-Wasm plugins inside `SurrealQL`**, lock-free MVCC in-memory engine, **synced writes by default**, concurrent HNSW/DiskANN vector indexes, `DEFINE API`, built-in **Agent Memory** (typed temporal provenance + MCP), and **`SurrealDB Earth`** (serverless on **Cloudflare**).
- **`FalkorDB` (`v4.22 -> v6.0` autumn 2026)**:
  - Stores graph adjacency as sparse matrices and executes `openCypher` traversals via **`GraphBLAS`** linear algebra over Redis and Bolt protocols.

## Design Trade-Offs & Failure Modes

- **Single-Node Ceiling (`LadybugDB` & `FalkorDB`)**: Neither shards or replicates a graph across servers natively; `FalkorDB` is also **SSPL** (restricting hosted-service offerings).
- **Rapid Release Churn (`SurrealDB` `3.0` -> `4.1` in 10 months)**: `SurrealDB` shipped major `3.x` and `4.x` lines quickly in 2026 with multiple query-planner/index patch fixes (`3.3.4`, `4.0.2`, `4.1.2`), requiring careful version pinning and regression testing; vendor benchmarks (`141k ops/s`, `8–22x` graph speedup vs. `2.x`) should be validated on real workloads.

## Cross-Platform, Wasm & Android Implications

- Both **`LadybugDB`** (MIT C++/Wasm/Rust bindings) and **`SurrealDB`** (Rust + Wasm plugins + Cloudflare Earth) run embedded in local-first/desktop/edge environments without heavy JVM overhead (unlike Neo4j).

## Concrete Relevance to `developing-today/code`

- **Cloudflare & Embedded Graph Options**: Evaluate **[`SurrealDB 4` (`Earth` on Cloudflare + Wasm plugins)](surrealdb-4-cloudflare-earth-and-wasm-plugins-evaluation.md)** and **[`Spanner Graph` vs. embedded `LadybugDB`](spanner-graph-algorithms-vs-ladybugdb-for-fleet-and-id.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Kuzu` archived Oct 2025 -> `LadybugDB` MIT fork (`v0.22.3` Nov 2026, multi-label nodes, zero-copy `Arrow`/`DuckDB`/`Parquet`, `CREATE GRAPH`/`USE`, Rust/Wasm bindings), `SurrealDB 3.0` (Feb 17, 2026: Wasm plugins, streaming planner, synced writes, `DEFINE API`, Cloudflare `Earth`) through `4.1.2` (Dec 18, 2026), and `FalkorDB` (`GraphBLAS`, SSPL, Redis/Bolt, single-node) are verified from `gdotv.com`, `faun.dev`, and `surrealdb.com/releases`.
- **Vendor Claims**: `SurrealDB 3.x` `141k ops/s` mixed CRUD and `8–22x` graph speedups are vendor-published `crud-bench` results.

## Primary Citations

- [G.V() Blog — `Kuzu`'s Legacy & `LadybugDB` Embedded Graph Databases (May 28, 2026)](https://gdotv.com/blog/kuzu-legacy-embedded-graph-database-landscape/)
- [FAUN — `FalkorDB` vs. `LadybugDB` (`v0.22.3`, MIT vs. SSPL, 2026)](https://faun.dev/toolbox/falkordb-vs-ladybug/)
- [`SurrealDB` — Release Notes & Changelog (`3.0` through `4.1.2`, Dec 18, 2026)](https://surrealdb.com/releases)
- [`SurrealDB` — `SurrealDB 3.0` Highlights (Wasm Extensions, Synced Writes & Cloudflare `Earth`)](https://surrealdb.com/3.0)
