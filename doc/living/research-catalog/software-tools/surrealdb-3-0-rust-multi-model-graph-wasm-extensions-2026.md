---
slug: surrealdb-3-0-rust-multi-model-graph-wasm-extensions-2026
title: "SurrealDB 3.0 (Feb 2026) & SurrealDB Earth (Cloudflare): Rust Multi-Model Graph/Vector DB, Lock-Free MVCC & Wasm Plugins"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - surrealdb-3-wasm-surrealism-vs-sqlite-id.md
  - spanner-graph-iso-gql-data-boost-spanner-omni-2026.md
---

# `SurrealDB 3.0` (Feb 2026) & `SurrealDB Earth` (Cloudflare): Rust Multi-Model Graph/Vector DB, Lock-Free MVCC & Wasm Plugins

## Summary

Released **February 17, 2026**, **`SurrealDB 3.0`** is a major Rust multi-model database milestone unifying document, graph, vector, relational, time-series, and first-class file/object storage—introducing **synced writes by default**, a **lock-free MVCC in-memory engine**, a **streaming query planner** with concurrent HNSW index writes, **Rust-to-Wasm in-engine extensions (`Surrealism`)**, and serverless deployment on Cloudflare (**`SurrealDB Earth`**).

## Architecture & Evolution

- **Storage, Durability & Planner Overhaul (`SurrealDB 3.0`, Feb 2026)**:
  - **Synced Writes by Default**: Confirms writes only after durable commit rather than relying on delayed OS flushes, fixing a frequent historical production criticism.
  - **ID-Based Storage Keys & Lock-Free MVCC**: Replaces verbose string keys with compact stable IDs (enabling future resource renames and smaller disk footprints) and ships a lock-free ACID in-memory engine with optional background persistence.
  - **Streaming Planner & Concurrent Indexing**: Streams query results incrementally, supports concurrent writes on HNSW vector indexes, and runs index builds in concurrent batches rather than blocking inside one giant transaction.
- **Programmability & Graph Ergonomics**:
  - **`Surrealism` (Wasm Extensions)**: Compiles Rust directly to **WebAssembly plugins** executed inside SurrealQL right next to the data.
  - **Schema-Level Bidirectional Record References** (kept in sync automatically by the DB), **`COMPUTED` fields** (replacing older futures via a clean value/expression split), stabilized **`DEFINE API`** HTTP routes/middleware, client-side multi-call transactions, and stable GraphQL on by default.

## Design Trade-Offs & Failure Modes

- **Multi-Model Breadth vs. Battle-Tested Specialization**: Collapsing graph, vector, document, file pointers, HTTP middleware (`DEFINE API`), and agent memory into one engine cuts middleware glue, but places high trust in a rapidly evolving query planner and proprietary SurrealQL (not ISO GQL or standard SQL).
- **Wasm Plugin Sandboxing Overhead**: In-engine `Surrealism` plugins eliminate network round-trips, yet heavy CPU work inside database query paths must be bounded carefully so plugins don't starve OLTP queries.

## Cross-Platform, Wasm & Android Implications

- Written in Rust with embedded, edge/browser, and **Cloudflare serverless (`SurrealDB Earth`)** deployment targets, plus Wasm plugins (`Surrealism`) and 1.0 Go/Java/Rust/TS SDKs.

## Concrete Relevance to `developing-today/code`

- **Embedded & Edge Multi-Model Store (`id`, `super`, Cloudflare)**: Evaluate **[`SurrealDB 3.0` (`Surrealism` Wasm plugins + bidirectional graph refs) vs. embedded SQLite](surrealdb-3-wasm-surrealism-vs-sqlite-id.md)** for local-first knowledge graphs and agent memory.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `SurrealDB 3.0` release date (`2026-02-17`), 11 release highlights (streaming query planner + concurrent HNSW writes, `Surrealism` Rust-to-Wasm extensions, first-class file buckets/pointers, lock-free MVCC in-memory engine, concurrent batched indexing, client-side transactions, `DEFINE API`, bidirectional record references, `COMPUTED` fields replacing futures, ID-based storage keys, synced writes by default, GraphQL stable by default, `SurrealDB Earth` serverless on Cloudflare) are verified from `surrealdb.com/3.0` and `surrealdb.com/blog` (Feb 17, 2026).

## Primary Citations

- [SurrealDB — `SurrealDB 3.0` Release Highlights & Architecture Overview](https://surrealdb.com/3.0)
- [SurrealDB Blog — Introducing `SurrealDB 3.0` (Feb 17, 2026)](https://surrealdb.com/blog/introducing-surrealdb-3-0--the-future-of-ai-agent-memory)
