# TypeDB 3.x (2025–2026): Rust Rewrite, Polymorphic TypeQL 3, RocksDB Storage, Vector Types & MPL 2.0 Licensing

- **Slug**: `typedb-3-2025-2026-rust-polymorphic-graph-typeql-3-rocksdb-vectors-and-mpl2-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2`
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related Catalog Items**:
  - [TypeDB 3 TypeQL vs Oxigraph and Spanner Graph for Atlas (Starter)](./typedb-3-typeql-vs-oxigraph-and-spanner-graph-for-atlas-starter.md)
  - [Oxigraph 0.5.13 Rust RDF 1.2 & SPARQL 1.2](./oxigraph-0513-rust-rdf-12-sparql-12-graph-db-rocksdb-and-wasm-2026.md)
  - [Google Cloud Spanner Graph ISO GQL](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)

## 1. Architecture & Data Model

TypeDB 3.0 (publicly launched February 11, 2025, evolving through `TypeDB 3.10.x` and `typeql 3.13.0` in 2026) is a complete Rust rewrite of the former Java-based TypeDB 2.x polymorphic database ([TypeDB 3.0 Release Announcement](https://typedb.com/blog/typedb-3-0-is-now-live), [typeql Releases](https://github.com/typedb/typeql/releases)). Rather than modeling data as raw relational tables or untyped labeled property graphs, TypeDB implements the **Polymorphic Entity-Relation-Attribute (PERA)** model:

- **Entities, Relations (n-ary, hypergraph-capable, and role-bearing), and Attributes** form a strongly typed inheritance hierarchy (`sub`, `owns`, `plays`, `relates`) enforced natively by the database.
- **RocksDB Storage Engine**: TypeDB 3 encodes concepts into RocksDB grouped by type and connection to preserve data locality and sustain predictable disk-backed I/O once datasets exceed available RAM ([TypeDB 3 Benchmarks](https://typedb.com/blog/first-look-at-typedb-3-benchmarks)).
- **Automatic Indexing**: TypeDB automatically maintains indices for dynamic and ad-hoc polymorphic query patterns, trading ~30–40% higher on-disk footprint for zero manual index tuning compared to property graph databases.
- **Functions Replacing Rules & Query Pipelining**: TypeDB 3.0 replaced 2.x backward-chaining rules with composable **TypeQL 3 functions** (reusable subqueries) and multi-stage **query pipelines** (combining read, transform, and write stages without client round-trips), plus native schema constraints (cardinality, value range, value enumeration) ([TypeDB 3.0 Release Announcement](https://typedb.com/blog/typedb-3-0-is-now-live)).
- **2026 Language & Loader Additions**: `typeql 3.13.0` adds a native **`vector` value type** for embeddings, `@doc` and `@meta` schema annotations queryable via `get_meta(...)`, namespaced builtin functions (`a::b::c`), `given` pipeline stages, `isset` constraints, and schema type renaming (`redefine old-label label new-label;`) ([typeql Releases](https://github.com/typedb/typeql/releases)). On the storage side, TypeDB introduced a parallelized, nearly read-free **optimized database import** path achieving up to 100k relations/sec in vendor testing when input obeys Attributes-Entities-Relations (AER) ordering and type-local `u64` IDs ([TypeDB Releases](https://github.com/vaticle/typedb/releases)).

## 2. History & Evolution

Originally developed as Grakn and later TypeDB 2.x on the JVM, the database suffered from high JVM memory overhead and ingestion bottlenecks (in TypeDB's own 2025 TPC-C comparison, TypeDB 2.x failed to finish loading 200 warehouses). Rebuilding the engine in Rust for 3.0 simplified concurrency and memory layout, introduced an HTTP API alongside gRPC drivers (Rust, Python, TypeScript/HTTP, Java, C, C#), and added an official Model Context Protocol (MCP) integration ([TypeDB Drivers](https://typedb.com/docs/home/install/drivers/), [TypeDB Editions](https://typedb.com/editions)).

## 3. Design Trade-offs & Failure Modes

| Dimension                   | Verified Fact                                                                                                                                                                                                            | Trade-off / Failure Mode                                                                                                                                                                                                            |
| :-------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Clustering & HA**         | TypeDB CE (MPL 2.0) is **single-server only**; multi-node clustering, replication, and automatic failover require commercial **TypeDB Cloud** or **TypeDB Enterprise** ([TypeDB Editions](https://typedb.com/editions)). | Self-hosted open-source deployments have no built-in Raft/Paxos HA; resilience depends on external block-storage replication (e.g., LINSTOR/DRBD) and export/import backups.                                                        |
| **Query Planner Maturity**  | Vendor TPC-C analysis notes single-threaded linear execution trees and over-fetching before filtering on `Stock Level` queries ([TypeDB 3 Benchmarks](https://typedb.com/blog/first-look-at-typedb-3-benchmarks)).       | Analytical or selective multi-hop aggregations can scan excess candidates until bushy join plans and intra-query parallelism land.                                                                                                  |
| **Optimized Import Safety** | Read-free AER import skips mapping tables and existence checks ([TypeDB Releases](https://github.com/vaticle/typedb/releases)).                                                                                          | Upstream explicitly warns that dangling references in the fast-import stream will **corrupt the dataset**; `>16`-byte strings, structs, and vectors still require hash probes, and `plays` cardinality bounds degrade import speed. |
| **Storage Footprint**       | Automatic polymorphic indices used ~24 GB vs Neo4j's 17 GB at 100 warehouses and ~100 GB vs 70 GB at 400 warehouses ([TypeDB 3 Benchmarks](https://typedb.com/blog/first-look-at-typedb-3-benchmarks)).                  | Predictable ad-hoc query support comes at ~40% higher NVMe disk consumption.                                                                                                                                                        |

## 4. Benchmarks & Performance (Vendor Claims vs. Verified Context)

- **Vendor Benchmark (`TypeDB 3.4.1` vs `Neo4j v5.26.5`, Sep 2025)**: Single-threaded TPC-C on OVH `c3-16` (8 vCPUs, 16 GB RAM, 200 GB NVMe, Ubuntu 24.10) scaling from 100 warehouses (~100k entities, 50M relations, 150M attributes) to 400 warehouses (~400k entities, 200M relations, 600M attributes).
  - **Vendor claim**: TypeDB 3.4.1 was **3–5× faster than TypeDB 2.x**, completed **~75% more workloads than Neo4j at 400 warehouses** (degrading ~25% from 100 to 400 warehouses vs. Neo4j's ~51% drop once the dataset exceeded 16 GB RAM), and held worst-case durable commit latency **under 200 ms** ([TypeDB 3 Benchmarks](https://typedb.com/blog/first-look-at-typedb-3-benchmarks)).
  - **Verification caveat**: These are single-threaded vendor-run TPC-C benchmarks against manually indexed Neo4j 5.26.5; independent multi-client concurrent OLTP/graph traversal benchmarks (e.g., LDBC SNB) against Neo4j 2025/2026 CalVer or SurrealDB 3/4 remain a research gap.

## 5. Standards, Licensing & Cross-Platform / Wasm / Android Implications

- **Standards**: TypeQL 3 is a proprietary conceptual query language (not ISO GQL, Cypher, or W3C SPARQL), though its `typeql` Rust parser crate is published on `crates.io` (`cargo add typeql@3.13.0`).
- **Licensing**: TypeDB CE is **MPL 2.0** with all schema constraints, TypeQL features, HTTP API, Studio, and MCP server unlocked; RBAC and audit logging are listed as planned for Enterprise only ([TypeDB Editions](https://typedb.com/editions)).
- **Wasm & Android**: Because TypeDB 3 embeds C++ RocksDB, the full database server does **not** compile to `wasm32` or run natively as an embedded Android library (unlike Oxigraph's pure-Rust `wasm32` in-memory store). Client access from web/Wasm or Android apps works via the **TypeScript/HTTP API** or gRPC drivers ([TypeDB Drivers](https://typedb.com/docs/home/install/drivers/)).

## 6. Concrete Relevance to Our Projects (`Atlas`, `Super`, `id`, `Fleet`)

- **`Atlas` Knowledge & Dependency Graphs**: TypeDB 3's n-ary hypergraph relations, strict subtype/cardinality constraints, and `@doc`/`@meta` annotations fit rich semantic schemas (e.g., Nix/crate dependency provenance, hardware topology, or ROC Arcade catalog relationships) far more cleanly than binary-edge property graphs.
- **`Super` & `Fleet` Policy/Entity Modeling**: TypeQL 3 functions allow expressing recursive permission or ownership traversals directly in the database, though TypeDB CE's single-node licensing limit means it cannot replace a multi-node ReBAC engine like SpiceDB or OpenFGA for HA production AuthZ.
- **Homelab / NixOS**: Single-node TypeDB CE can be paired with LINSTOR/DRBD or Longhorn replicated volumes for crash recovery, and exposed to LLM tooling over its native MCP server.

## 7. Primary Citations & Links

1. [TypeDB 3.0 is now live (Official Blog, Feb 2025)](https://typedb.com/blog/typedb-3-0-is-now-live)
2. [First look at TypeDB 3 benchmarks (Official Blog, Sep 2025)](https://typedb.com/blog/first-look-at-typedb-3-benchmarks)
3. [Compare TypeDB Editions & MPL 2.0 Licensing](https://typedb.com/editions)
4. [typedb/typeql GitHub Releases (`3.13.0`)](https://github.com/typedb/typeql/releases)
5. [vaticle/typedb GitHub Releases (Optimized Import)](https://github.com/vaticle/typedb/releases)
6. [TypeDB 3.x Drivers Documentation](https://typedb.com/docs/home/install/drivers/)
7. [typedb-mcp DESIGN.md (HTTP API & gRPC probe against TypeDB 3.10.4, May 2026)](https://github.com/tilmon-engineering/typedb-mcp/blob/main/DESIGN.md)
