# Starter Draft: Oxigraph (`wasm32` + RDF 1.2 + `oxrdfcanon`) vs. SurrealDB & Spanner Graph for `Atlas`

- **Slug**: `oxigraph-wasm-and-rdf-12-vs-surrealdb-and-spanner-graph-for-atlas-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`oxigraph-0513-rust-rdf-12-sparql-12-graph-db-rocksdb-and-wasm-2026.md`](./oxigraph-0513-rust-rdf-12-sparql-12-graph-db-rocksdb-and-wasm-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Evaluate Oxigraph `0.5.13` (`MIT/Apache-2.0`, `oxrdfcanon` canonical hashing, `spareval` standalone SPARQL evaluator, pure-Rust `wasm32` store) against SurrealDB 4 and Spanner Graph for `Atlas` semantic metadata graphs and deterministic `id` graph content-addressing.

## Open Questions for `r2` Promotion

1. What is the `wasm32` brotli bundle size of `oxigraph` (`default-features = false`) vs. just `oxrdf` + `oxrdfcanon` + `spareval` for `id-web` / Cloudflare Workers?
2. How fast is `oxigraph 0.5.13` (after `Store::update_statistics()`) on 100K–1M triple `Atlas` dependency/catalog queries?
3. Can `oxrdfcanon` + `BLAKE3` provide deterministic graph-level content hashes for local-first `id` sync?
