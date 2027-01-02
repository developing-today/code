# TypeDB 3 TypeQL vs Oxigraph RDF 1.2 and Spanner Graph for Atlas (Starter Draft)

- **Slug**: `typedb-3-typeql-vs-oxigraph-and-spanner-graph-for-atlas-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter draft — queued for `r2` benchmark & schema prototype)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [TypeDB 3.x Rust Polymorphic Graph, TypeQL 3 & RocksDB](./typedb-3-2025-2026-rust-polymorphic-graph-typeql-3-rocksdb-vectors-and-mpl2-2026.md)
  - [Oxigraph 0.5.13 Rust RDF 1.2 & SPARQL 1.2](./oxigraph-0513-rust-rdf-12-sparql-12-graph-db-rocksdb-and-wasm-2026.md)
  - [Google Cloud Spanner Graph ISO GQL](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)

## Research Questions for `r2`

1. **Modeling Expressivity**: Compare modeling `Atlas` multi-party dependency/provenance relations (n-ary edges + cardinality constraints + `@meta` hints) in TypeQL 3 vs. RDF 1.2 triple terms (`Oxigraph 0.5.13`) vs. ISO GQL property graphs (`Spanner Graph`).
2. **Embedded / Wasm vs. Server Footprint**: Quantify when `Oxigraph`'s pure-Rust `wasm32` in-memory store wins over `TypeDB 3` CE (RocksDB server over HTTP/gRPC) for browser/edge `Atlas` views.
3. **Ingestion & Query Planner Benchmark**: Test TypeDB 3's read-free AER fast loader and `Stock Level`-style selective aggregations on a 1M-relation synthetic `Atlas` graph.

## Living Roc Host ABI Cross-Reference

Embedded Wasm and server-backed Atlas graph views integrated with `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `594f7369d4a1`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
