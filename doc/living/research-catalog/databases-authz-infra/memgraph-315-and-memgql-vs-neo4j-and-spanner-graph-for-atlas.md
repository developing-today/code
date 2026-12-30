# `Memgraph 3.15` & `MemGQL` vs. `Neo4j` & `Spanner Graph` for `Atlas`

- **Status**: `r2` (Deep Research Promotion from `r1`, `2026-12-27`)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [memgraph-38-to-315-2025-2026-cpp-graph-db-supernode-writes-memgql-federation-vector-single-store-and-mcp-server-2026.md](./memgraph-38-to-315-2025-2026-cpp-graph-db-supernode-writes-memgql-federation-vector-single-store-and-mcp-server-2026.md)
  - [spanner-graph-gql-vs-self-hosted-graph-for-atlas-and-fleet.md](./spanner-graph-gql-vs-self-hosted-graph-for-atlas-and-fleet.md)

## 1. Executive Summary & Selection Matrix

Evaluating **Memgraph `3.15`** (native C++ in-memory property graph + WAL/snapshots + vector/text search + **MemGQL** Rust federation engine + `memgraph/memgql-mcp`) against **Neo4j** (JVM disk-backed + Causal Clustering) and **Google Cloud Spanner Graph** (managed globally distributed ISO GQL) for **`Atlas`** knowledge-graph and GraphRAG workloads comes down to three hard boundaries: **RAM budget**, **Enterprise license gates**, and **Postgres (`CloudNativePG`) federation**.

| Dimension                       | Memgraph `3.15` + `MemGQL`                                                                                | Neo4j (`2025.x`–`2026` CalVer)                     | Google Cloud Spanner Graph                       |
| :------------------------------ | :-------------------------------------------------------------------------------------------------------- | :------------------------------------------------- | :----------------------------------------------- |
| **Runtime & Storage**           | Native C++ in-memory primary store + WAL/snapshots                                                        | JVM (`Java 21+`) disk-backed + off-heap page cache | Managed distributed storage (TrueTime + Paxos)   |
| **Community vs. Paid License**  | **BSL 1.1** (Community) vs. **MEL** (Enterprise, memory-capped key)                                       | GPLv3 (Community) vs. Commercial Enterprise        | Managed GCP pay-as-you-go (zero self-hosted ops) |
| **HA & Multi-Tenancy**          | Manual failover in Community; **auto-failover HA & multi-tenancy require Enterprise**                     | Causal Clustering & multi-DB require Enterprise    | Built-in multi-region HA & IAM                   |
| **Vector + Graph Single-Store** | Native vector + text search included in Community (index ACLs require Enterprise)                         | Native vector index + Cypher                       | Vector search + ISO GQL + SQL/PGQ                |
| **Postgres Federation**         | **MemGQL** (Rust + Apache Arrow + `postgres` / `tokio-postgres-rustls` + `neo4rs` + `duckdb` + `iceberg`) | External ETL / APOC JDBC                           | Native SQL + GQL over same Spanner tables        |

## 2. History & Architecture Evolution

- **Memgraph's C++ In-Memory Core**: Built from scratch in C++ to avoid JVM garbage-collection pauses and disk random-I/O bottlenecks during real-time graph traversals, Memgraph keeps hot graph topology in RAM while persisting durability via snapshots and write-ahead logs (WAL) ([Memgraph Community & Enterprise Docs](https://memgraph.com/docs/database/getting-started/community-and-enterprise)).
- **MemGQL Federation & MCP (`memgraph/memgql-mcp`)**: Memgraph's **MemGQL** federation layer is written in **Rust** on top of `antlr4rust`, **Apache Arrow** (`arrow-array`, `arrow-schema`), `tokio`, `neo4rs` (Bolt driver), `postgres` / `tokio-postgres-rustls`, `duckdb`, `iceberg`, `clickhouse`, and `redb` (local telemetry buffer), paired with an MCP server (`memgraph/memgql-mcp`) for AI-agent graph querying ([Memgraph — MemGQL Licensing & Architecture](https://memgraph.com/docs/memgraph-zero/memgql/licensing)).
- **Neo4j Disk-Backed Ecosystem**: Neo4j (`Java 21+`, cluster discovery v2) remains the default for petabyte/multi-hundred-GB historical graphs that exceed single-node RAM, trading peak single-hop latency and JVM heap overhead for disk-spilling stability and mature BI tooling ([Memgraph vs. Neo4j 2025 Comparison](https://medium.com/decoded-by-datacast/memgraph-vs-neo4j-in-2025-real-time-speed-or-battle-tested-ecosystem-66b4c34b117d)).

## 3. Licensing Boundary: What Requires Paid Memgraph Enterprise (MEL)?

Answering `r1` Open Question #2 directly from Memgraph's official edition matrix ([Memgraph Community & Enterprise Docs](https://memgraph.com/docs/database/getting-started/community-and-enterprise)):

- **Included in Free Memgraph Community (BSL 1.1)**:
  - Full Cypher querying, indexes, constraints, storage modes, snapshots + WAL durability.
  - Basic users & passwords, replication with **manual failover**, vector search & text search, and static MAGE graph algorithms.
- **Strictly Gated Behind Memgraph Enterprise (MEL, memory-capped license key)**:
  - **HA & Multi-Tenancy**: High availability with **automatic failover**, coordinator authentication, system replication of users/roles/databases, multi-tenancy, tenant profiles, per-database backup/restore, CRON snapshot schedules.
  - **Security & Observability**: RBAC, LBAC, PBAC, OIDC/SAML/LDAP SSO, audit logs, HTTP Prometheus metrics + Grafana/Helm alerts, `SHOW MEMORY INFO`, access control on vector/text indexes.
  - **Execution & Migration**: **Parallel query execution**, dynamic MAGE graph algorithms, **TTL**, `cross_database` migration module, and bulk import in analytical mode on HA clusters.
- **MemGQL Licensing**: **MemGQL Community** is free of charge with **no official support, SLAs, or guaranteed maintenance**; **MemGQL Enterprise** requires MEL ([Memgraph — MemGQL Licensing](https://memgraph.com/docs/memgraph-zero/memgql/licensing)).

## 4. RAM Footprint, Benchmarks & `CloudNativePG` Federation

- **RAM Footprint vs. Neo4j (Open Question #1)**: In Memgraph's published mixed-workload benchmark against Neo4j, Memgraph reported `~1.09 ms` vs. `27.96 ms` on 1-hop expansion (`25x` faster), `102x–125x` higher throughput on mixed read/write/analytical workloads (`W1`–`W4`), and roughly **`1/4` the peak memory usage of Neo4j** because it avoids JVM heap/GC overhead ([Memgraph vs. Neo4j Performance Comparison](https://memgraph.com/blog/memgraph-vs-neo4j-performance-benchmark-comparison)). _Caution_: this is a vendor-authored benchmark; adding dense float32 vector indexes (`1536`-dim = `~6 KB`/node raw before HNSW graph overhead) on top of a `10M`-edge `Atlas` graph shifts RAM sizing from topology-bound to vector-embedding-bound (e.g., `1M` nodes × `6 KB` ≈ `6 GB` raw vectors alone before HNSW + property overhead).
- **Federating `MemGQL` Against `CloudNativePG 1.30` (Open Question #3)**: Because `MemGQL` natively links `postgres` / `tokio-postgres-rustls` and `arrow-array` alongside `neo4rs` ([Memgraph — MemGQL Licensing](https://memgraph.com/docs/memgraph-zero/memgql/licensing)), it can query a `CloudNativePG` PostgreSQL cluster over TLS and join Arrow record batches with Memgraph Bolt results without custom ETL. However, cross-engine joins incur network RTT + Arrow materialization overhead; keep high-frequency transactional joins inside `CloudNativePG` (or `Spanner Graph`) and reserve `MemGQL` federation for analytical/GraphRAG enrichment queries.

## 5. Failure Modes & Cross-Platform / Edge Implications

1. **OOM Crash on Unbounded In-Memory Growth**: Without Enterprise `TTL` or `SHOW MEMORY INFO` + Prometheus alerts, a Community Memgraph node ingesting unbounded `Atlas` vectors/edges will hit Linux OOM-killer. Enforce hard container memory limits, external ingestion quotas, and periodic snapshot backups.
2. **License-Expiry Feature Cutoff**: On Enterprise trials or expired MEL keys, Enterprise features stop working immediately (data remains intact, but auto-failover HA, RBAC, and parallel execution halt) ([Memgraph Community & Enterprise Docs](https://memgraph.com/docs/database/getting-started/community-and-enterprise)).
3. **Cross-Platform / Wasm / Android**: Neither Memgraph (C++ server) nor Neo4j (JVM server) runs embedded in Wasm or Android clients; both are server-side infrastructure reachable over Bolt/HTTP/MCP. For local-first embedded graphs on `id` desktop/mobile/Wasm, pair `Atlas` server queries with local SQLite/`id-store` caching.

## 6. Epistemic Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts**:
  - Memgraph Community is licensed under BSL 1.1; auto-failover HA, multi-tenancy, RBAC/LBAC/PBAC, OIDC/SAML, Prometheus HTTP metrics, TTL, parallel execution, and dynamic MAGE algorithms require a paid MEL Enterprise license ([Memgraph Community & Enterprise Docs](https://memgraph.com/docs/database/getting-started/community-and-enterprise)).
  - MemGQL is built in Rust using `antlr4rust`, `arrow-array`, `postgres`, `tokio-postgres-rustls`, `neo4rs`, `duckdb`, `iceberg`, `clickhouse`, and `redb`; MemGQL Community carries no SLA or official support ([Memgraph — MemGQL Licensing](https://memgraph.com/docs/memgraph-zero/memgql/licensing)).
- **Vendor / Author Claims**:
  - Memgraph's benchmark blog claims `25x` lower 1-hop latency, `~120x` higher mixed-workload throughput, and `~1/4` peak RAM usage versus Neo4j ([Memgraph vs. Neo4j Performance Comparison](https://memgraph.com/blog/memgraph-vs-neo4j-performance-benchmark-comparison)).
- **Speculation & Unverified Hypotheses**:
  - Actual `10M`-edge + HNSW vector RAM usage for `Atlas` and exact `MemGQL` ↔ `CloudNativePG 1.30` p95 federated join latency have not been measured on our homelab/Fleet cluster and require a reproducible load-test benchmark.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Fleet` & `Atlas`**: **Memgraph Community (BSL 1.1)** is a strong fit for single-tenant homelab/dev `Atlas` GraphRAG + MCP (`memgraph/memgql-mcp`) prototyping where low latency and low RAM beat JVM overhead. Once `Atlas` needs **automatic HA failover, multi-tenant isolation, RBAC/OIDC, or Prometheus metrics**, either budget for Memgraph Enterprise (MEL) or route production multi-tenant workloads to **Spanner Graph** (avoiding self-hosted Enterprise licensing and RAM ceilings) while keeping relational truth in `CloudNativePG`.
- **`id` & `Launchpad`**: Never expose Memgraph Bolt directly to browser/Wasm or untrusted `Launchpad` edge clients; front `Atlas` behind an authenticated `id`/`Fleet` API gateway (or MCP server) with strict query timeouts and row limits.
- **`Super` & `Roc`**: No direct runtime dependency; `Atlas` serves as an offline/cloud knowledge-graph and research-indexing backend rather than a local game/host store.

## 8. Primary Citations

- [Memgraph Docs — Community and Enterprise Editions & Licensing](https://memgraph.com/docs/database/getting-started/community-and-enterprise)
- [Memgraph Docs — MemGQL Licensing & Third-Party Rust/Arrow/Postgres Architecture](https://memgraph.com/docs/memgraph-zero/memgql/licensing)
- [Memgraph Blog — Memgraph vs. Neo4j: A Performance Comparison](https://memgraph.com/blog/memgraph-vs-neo4j-performance-benchmark-comparison)
- [Memgraph vs. Neo4j in 2025: Real-Time Speed or Battle-Tested Ecosystem — Medium](https://medium.com/decoded-by-datacast/memgraph-vs-neo4j-in-2025-real-time-speed-or-battle-tested-ecosystem-66b4c34b117d)
