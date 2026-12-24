# Oxigraph (`0.5.6`–`0.5.13`, 2026): Pure-Rust RDF 1.2 / SPARQL 1.2 Graph Database, RocksDB 10.7 & `wasm32` Support

- **Slug**: `oxigraph-0513-rust-rdf-12-sparql-12-graph-db-rocksdb-and-wasm-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`oxigraph-wasm-and-rdf-12-vs-surrealdb-and-spanner-graph-for-atlas-starter.md`](./oxigraph-wasm-and-rdf-12-vs-surrealdb-and-spanner-graph-for-atlas-starter.md), [`surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md`](./surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md), [`google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md`](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

Oxigraph (`oxigraph/oxigraph`, dual-licensed **MIT / Apache-2.0**) is a modular Rust graph database implementing the W3C **RDF** and **SPARQL** standards, packaged as an embeddable Rust library, a standalone CLI/HTTP server (SPARQL 1.1 Protocol & Graph Store Protocol), `pyoxigraph` Python bindings, and a **WebAssembly NPM package** ([GitHub — oxigraph/oxigraph](https://github.com/oxigraph/oxigraph), [Lib.rs — oxigraph](https://lib.rs/crates/oxigraph)). Across 2026 (`0.5.6` in March 2026 through **`0.5.13`** on October 22, 2026, compiled on Rust 2024 edition with ~132K monthly downloads), Oxigraph added preliminary **W3C RDF 1.2 and SPARQL 1.2** support (triple terms, annotation syntax `{| ?p2 ?o |}`, directional language strings, double negation `!!`), split out a standalone `spareval` SPARQL evaluator crate, upgraded persistent storage to **RocksDB `10.7.5`** with persisted join-ordering statistics (`Store::update_statistics()`), and introduced parallel N-Triples/N-Quads slice parsing ([CHANGELOG](https://github.com/oxigraph/oxigraph/blob/main/CHANGELOG.md), [Lib.rs](https://lib.rs/crates/oxigraph)).

## Architecture & Modular Crate Ecosystem

1. **Composable Rust Crates (Zero Forced Monolith)**:
   - Data model & canonicalization: `oxrdf` (with optional `serde`), `oxrdfcanon` (W3C RDF Dataset Canonicalization—useful for deterministic content hashing!), `oxsdatatypes` (XML Schema datatypes).
   - Streaming I/O: `oxrdfio` unifying `oxttl` (N-Triples, N-Quads, Turtle, TriG, N3), `oxrdfxml`, and `oxjsonld` (JSON-LD), with `RdfParser::split_slice_for_parallel_parsing` for multi-core bulk ingestion.
   - Query stack: `spargebra` (SPARQL parser), `sparopt` (algebra optimizer), `spareval` (standalone SPARQL evaluator decoupled from Oxigraph storage), `sparesults` (XML/JSON/CSV/TSV result formats), and `spargeo` (partial GeoSPARQL, decoupled from `spareval` in `0.5.x`) ([GitHub](https://github.com/oxigraph/oxigraph), [CHANGELOG](https://github.com/oxigraph/oxigraph/blob/main/CHANGELOG.md)).
2. **Dual Storage Backends (RocksDB `10.7.5` vs. Pure-Rust In-Memory / Wasm)**:
   - **On-disk (default)**: RocksDB (`10.7.5`, requiring a C++20 compiler) with explicit `Store::start_transaction()` lifetime-checked transactions (commit explicitly or auto-rollback on drop) and `Store::update_statistics()` / `Store::optimize()` to refresh persisted join-ordering stats ([CHANGELOG](https://github.com/oxigraph/oxigraph/blob/main/CHANGELOG.md)).
   - **In-memory / `wasm32`**: Disabling the `rocksdb` default feature (`default-features = false`) compiles a pure-Rust in-memory store with zero C++ dependencies—this is the default configuration for WebAssembly builds and powers the official JS/Node NPM package ([Lib.rs](https://lib.rs/crates/oxigraph)).
3. **Standards Conformance (RDF 1.1/1.2 & SPARQL 1.1/1.2)**:
   - Near-full conformance to W3C RDF 1.1, SPARQL 1.1 (Query, Update, Federated Query), JSON-LD, and RDF Dataset Canonicalization, plus feature-gated (`rdf-12`, `sparql-12`) W3C RDF 1.2 / SPARQL 1.2 working drafts including quoted triple terms (replaces older RDF-star syntax) and directional language tags ([GitHub](https://github.com/oxigraph/oxigraph), [CHANGELOG](https://github.com/oxigraph/oxigraph/blob/main/CHANGELOG.md)).

## Design Trade-Offs & Failure Modes

| Dimension                | Oxigraph (`0.5.13`, RDF/SPARQL)                                          | Property Graphs (Memgraph / Neo4j / Spanner Graph / SurrealDB) | Trade-Off                                                                                                    |
| :----------------------- | :----------------------------------------------------------------------- | :------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------- |
| Standards & interop      | W3C RDF 1.1/1.2, SPARQL 1.1/1.2, JSON-LD, RDF Canonicalization           | ISO GQL / Cypher / SurrealQL                                   | Best-in-class semantic web, linked-data, and deterministic graph hashing (`oxrdfcanon`)                      |
| Embeddability & Wasm     | Native Rust crate + pure-Rust `wasm32` in-memory store (MIT/Apache-2.0)  | Usually server-first or heavier runtimes                       | Runs identically in Rust backends, Python (`pyoxigraph`), and browser/edge Wasm                              |
| Query optimizer maturity | Upstream warns SPARQL evaluation is "not optimized yet"                  | Mature cost-based/JIT property-graph planners                  | Not suited for heavy analytical multi-hop BI queries without careful indexing                                |
| Build toolchain          | RocksDB `10.7.5` requires C++20 compiler (Linux wheels need glibc 2.28+) | Varies                                                         | Use `default-features = false` for pure-Rust/Wasm/Nix fast builds when disk persistence is handled elsewhere |

### Key Failure Modes

- **Unoptimized Complex SPARQL Joins**: Upstream explicitly cautions that Oxigraph is under heavy development and SPARQL query evaluation has not been fully optimized yet ([GitHub](https://github.com/oxigraph/oxigraph)). Failing to run `Store::update_statistics()` / `oxigraph optimize` after bulk loads can cause poor join ordering.
- **RocksDB C++20 Cross-Compilation Overhead**: Upgrading to RocksDB `10.7.5` raised compiler requirements to C++20 (and glibc 2.28 for Linux Python wheels), adding Nix/Android cross-build weight if the `rocksdb` feature is enabled ([CHANGELOG](https://github.com/oxigraph/oxigraph/blob/main/CHANGELOG.md)).
- **Single-Node Scope**: Oxigraph is an embedded/single-node store, not a horizontally sharded distributed cluster (though SPARQL 1.1 Federated Query can fan out across endpoints).

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - `oxigraph 0.5.13` shipped October 22, 2026 (Rust 2024 edition, MIT/Apache-2.0, ~132,417 downloads/month, ~115K SLoC, used in 231 crates) ([Lib.rs](https://lib.rs/crates/oxigraph)).
  - `0.5.x` bumped RocksDB to `10.7.5`, added `Store::update_statistics()`, `SparqlEvaluator`, `spareval`, parallel `oxrdfio` slice parsing, and feature-gated RDF 1.2 / SPARQL 1.2 support ([CHANGELOG](https://github.com/oxigraph/oxigraph/blob/main/CHANGELOG.md)).
- **Unverified / Gaps**:
  - No standardized 2026 LDBC/WATDiv benchmark comparing `oxigraph 0.5.13` against LadybugDB or SurrealDB 4 is cited here; benchmark directly on `Atlas` metadata graphs before choosing it for latency-critical traversals.

## Cross-Platform, Wasm & Android Implications

- **Wasm & Cloudflare Workers**: Because `default-features = false` drops RocksDB cleanly, `oxigraph` (or just `oxrdf` + `oxrdfcanon` + `spareval`) compiles straight to `wasm32` for in-browser semantic graph queries (`id-web`, `Atlas` explorer) or edge Workers.
- **Android**: Pure-Rust in-memory mode avoids C++20 RocksDB NDK/16 KB page-size friction; if on-disk persistence is needed on Android, pairing `spareval` with SQLite or verifying RocksDB 16 KB ELF alignment is required.

## Relevance to `developing-today/code`

- **`Atlas` & `id` Semantic Metadata / Content Hashing**: `oxrdfcanon` (W3C RDF Dataset Canonicalization) + `BLAKE3` gives `id` and `Atlas` deterministic cryptographic hashing of structured linked-data graphs—something property graphs lack natively.
- **Permissive Dual License**: MIT/Apache-2.0 aligns cleanly with `developing-today/code` without BSL or source-available restrictions.
- **Next Action**: See starter evaluation [`oxigraph-wasm-and-rdf-12-vs-surrealdb-and-spanner-graph-for-atlas-starter.md`](./oxigraph-wasm-and-rdf-12-vs-surrealdb-and-spanner-graph-for-atlas-starter.md).

## Primary Sources

- [GitHub — oxigraph/oxigraph](https://github.com/oxigraph/oxigraph)
- [oxigraph/CHANGELOG.md](https://github.com/oxigraph/oxigraph/blob/main/CHANGELOG.md)
- [Oxigraph — Lib.rs](https://lib.rs/crates/oxigraph)
