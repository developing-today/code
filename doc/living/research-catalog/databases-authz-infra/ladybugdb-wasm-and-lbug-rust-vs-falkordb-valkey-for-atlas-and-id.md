# Starter Draft: LadybugDB (Wasm / `lbug` Rust) vs. FalkorDB 6.4 (Valkey) for Atlas & id

- **Slug**: `ladybugdb-wasm-and-lbug-rust-vs-falkordb-valkey-for-atlas-and-id`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b053`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [LadybugDB (KuzuDB Successor) and FalkorDB 6.2–6.4 (Rust/Valkey GraphBLAS) in 2026](./ladybugdb-kuzu-successor-and-falkordb-62-rust-valkey-graph-2026.md)
- **Related Articles**:
  - [Oxigraph Wasm & RDF 1.2 vs. SurrealDB & Spanner Graph for Atlas](./oxigraph-wasm-and-rdf-12-vs-surrealdb-and-spanner-graph-for-atlas-starter.md)
  - [Valkey 9.2 Forkless Cache & Streams vs. NATS JetStream & rqlite](./valkey-92-forkless-cache-and-streams-vs-nats-jetstream-and-rqlite-for-id-fleet-and-super-2026.md)

## Evaluation Scope

Compare two complementary graph tiers for **id** and **Atlas**:

- **Client/Embedded Tier**: **LadybugDB `v0.24.0`** (`MIT`) via Rust `lbug` crate and Wasm bindings for local-first graph + vector + FTS queries and zero-copy Parquet/Arrow inspection.
- **Server/Cluster Tier**: **FalkorDB `v6.4.0`** (`AGPLv3`/`SSPLv1`, Rust `libfalkordb`) loaded into **Valkey 9.2+** for multi-tenant, low-latency GraphRAG and dependency traversal.

## Open Questions to Verify in Next Pass

1. **Nix & Cross-Compile Packaging**: Verify building `lbug` (C++ static link via `cmake`) inside a Nix flake for Linux `x86_64`, macOS `aarch64`, Android NDK `r29`, and `wasm32` targets.
2. **ART vs. Hash Index Sizing**: Benchmark LadybugDB ART indexing vs. default hash indexing on a representative `id` workspace / dependency graph (100k–1M edges) using `disk_size_info()`.
3. **FalkorDB 6.4 on Valkey 9.2.2**: Validate `libfalkordb.so` loading, AOF/RDB forkless persistence interaction, and AGPLv3 network-service compliance boundaries for self-hosted Atlas services.
