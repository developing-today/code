# Memgraph (`3.8`–`3.15.0`, 2025–2026): C++ Real-Time Graph DB, Concurrent Supernode Writes, `MemGQL` Federation, Vector Single Store, and MCP Server

- **Status**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [memgraph-315-and-memgql-vs-neo4j-and-spanner-graph-for-atlas.md](./memgraph-315-and-memgql-vs-neo4j-and-spanner-graph-for-atlas.md)
  - [google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)
  - [surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md](./surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md)

## 1. Architecture & 2025–2026 Release Cadence (`v3.0` -> `v3.15.0`)

**Memgraph** is a C++ property-graph database speaking **openCypher** and **Bolt** wire protocol (drop-in compatible with Neo4j Bolt drivers), engineered for low-latency real-time graph traversal, streaming ingestion, and GraphRAG ([Memgraph Release Notes](https://memgraph.com/docs/release-notes); [Memgraph Blog](https://memgraph.com/blog)).

Across 2025–2026, Memgraph shipped rapid monthly releases from **`v3.0`** (Feb 2025) through **`v3.15.0`** (December 9, 2026):

- **`v3.8` (Feb 12, 2026) — Parallel Runtime, Supernode Concurrency & Vector Single Store**: Added a parallel execution runtime, **concurrent edge writes on supernodes** (removing a classic graph-DB write bottleneck during high-fan-in ingestion), atomic GraphRAG + vector single-store pipelines, and vendor-reported `85%` vector memory savings ([Memgraph Blog](https://memgraph.com/blog/categories/product)).
- **`Memgraph Zero` & `MemGQL` (May 5, 2026)**: Introduced a **federated ISO GQL engine** (`MemGQL`) capable of querying live external data sources in place using standard GQL over Bolt-compatible drivers without full ETL duplication ([Memgraph Blog](https://memgraph.com/blog)).
- **`v3.10`–`v3.11` (May–Jul 2026) — Multi-Tenancy & HA**: Hardened high-availability replication and simplified cross-database multi-tenant querying, observability, and access controls ([Memgraph Blog](https://memgraph.com/blog)).
- **`v3.15.0` (Dec 9, 2026)**: Enforced a breaking `*KSHORTEST` query syntax change—queries passing a filter lambda directly (`*KSHORTEST (r, n | <filter>)`) now error and must provide an explicit weight lambda first (`(r, n | 1) (r, n | <filter>)`) ([Memgraph Release Notes](https://memgraph.com/docs/release-notes)).
- **AI / MCP Ecosystem**: Published the **Memgraph MCP Server** on Docker Hub (Apr 2026, including experimental elicitation/sampling for LLM Cypher optimization), plus `SQL2Graph` and `Unstructured2Graph` ingestion tools (`Memgraph AI Toolkit`, updated Dec 2026) ([Memgraph Blog](https://memgraph.com/blog)).

## 2. Design Trade-Offs & Failure Modes

| Dimension                  | Memgraph (`3.15`)                              | Neo4j (`2025`–`2026`)                     | Spanner Graph                    |
| :------------------------- | :--------------------------------------------- | :---------------------------------------- | :------------------------------- |
| **Runtime & Memory Model** | C++ in-memory-first (no JVM GC pauses)         | JVM + off-heap page cache                 | Managed multi-shard Google cloud |
| **Query Language**         | openCypher + `MemGQL` (federated GQL)          | Cypher 25 + ISO GQL                       | ISO GQL + SQL interop            |
| **Supernode Ingestion**    | Concurrent edge writes on supernodes (`v3.8+`) | Lock contention requires careful modeling | Distributed split interleaving   |
| **Licensing & Packaging**  | BSL / Enterprise features for HA/multi-tenancy | GPLv3 Community / Enterprise gating       | Managed GCP Enterprise edition   |

- **Failure Modes & Constraints**:
  1. **RAM-Bound Cost Profile**: Memgraph's flagship latency comes from its in-memory storage engine; graphs exceeding host RAM require on-disk mode (trading away in-memory latency) or larger Threadripper memory allocations.
  2. **Rapid Minor-Version Syntax Churn**: Monthly `3.x` releases occasionally introduce breaking query syntax (e.g., `v3.15.0` `*KSHORTEST` weight-lambda requirement), demanding pinned container tags and CI query regression tests.
  3. **BSL / Enterprise Feature Split**: Production HA, multi-tenancy, and enterprise security controls live behind commercial/Enterprise tiers rather than pure permissive open source.

## 3. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: Memgraph `v3.5` (Aug 2025) through `v3.15.0` (Dec 9, 2026) release dates, `v3.15.0` `*KSHORTEST` breaking change, `v3.8` concurrent supernode edge writes & vector single store, `Memgraph Zero`/`MemGQL` May 2026 launch, `v3.10`–`v3.11` multi-tenancy, and Docker Hub `Memgraph MCP Server`.
- **Vendor Claims**: "`85%` vector memory savings" (`v3.8`) and GraphRAG hallucination-reduction metrics come from Memgraph's own release announcements; independent third-party LDBC/vector benchmarks should be verified before sizing RAM.
- **Speculation / Open Questions**: How cleanly `MemGQL` federates live PostgreSQL/CloudNativePG tables without creating N+1 query amplification.

## 4. Relevance to `Atlas`, `Super`, and Homelab

- **High-Speed Homelab Graph Alternative to JVM Neo4j**: On our Threadripper homelab (high RAM, NVMe, Kubernetes/Talos), C++ **Memgraph `3.15`** avoids JVM heap tuning while supporting Bolt drivers, concurrent supernode ingestion, and an official MCP server for agentic `Atlas` graph exploration.
- **Next Step**: Benchmark Memgraph `3.15` + `MemGQL` federation against Neo4j and Spanner Graph for `Atlas` in [memgraph-315-and-memgql-vs-neo4j-and-spanner-graph-for-atlas.md](./memgraph-315-and-memgql-vs-neo4j-and-spanner-graph-for-atlas.md).
