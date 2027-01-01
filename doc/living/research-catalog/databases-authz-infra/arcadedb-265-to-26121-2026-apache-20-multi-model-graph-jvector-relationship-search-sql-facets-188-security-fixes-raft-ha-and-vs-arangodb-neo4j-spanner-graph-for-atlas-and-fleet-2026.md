# ArcadeDB 26.5 to 26.12.1 (2026): Apache-2.0 Multi-Model Graph, JVector Relationship Search, SQL `FACETS`, 188 Security Fixes, Raft HA Hardening, and vs. ArangoDB, Neo4j, and Spanner Graph for `atlas` and `fleet`

- **Catalog Lane**: `databases-authz-infra` (Research Library Lane 4)
- **Last Verified**: `2026-12-30`
- **Primary Upstream**: [ArcadeDB 26.12.1 Release](https://arcadedb.com/blog/arcadedb-26-12-1/) | [ArcadeDB 26.11.1 Release](https://arcadedb.com/blog/arcadedb-26-11-1/) | [ArcadeDB 26.10.1 Release](https://arcadedb.com/blog/arcadedb-26-10-1/) | [ArcadeDB Time Series Guide](https://arcadedb.com/blog/time-series-line-protocol-promql-grafana/) | [ArcadeDB Blog Archive](https://arcadedb.com/blog/)
- **License**: Apache-2.0 (perpetual commitment published `2026-02-22`; no BSL/SSPL or Enterprise-gated features)
- **Linked Issue**: `Refs #20785`

---

## 1. Executive Summary & Architectural Thesis

**ArcadeDB** (created by OrientDB founder Luca Garulli, led by Arcade Data Ltd) is an **Apache-2.0**, JVM-based multi-model database unifying **Property Graph, Document, Key-Value, Vector, Full-Text, and Time-Series** storage inside a single ACID transaction boundary, with **five query languages** (SQL, native OpenCypher / Cypher 25 + ISO GQL subset, Gremlin, GraphQL, and MongoDB MQL) and **multi-protocol wire compatibility** (HTTP/JSON, gRPC, Neo4j Bolt, PostgreSQL wire, Redis wire, MongoDB wire, and MCP).

Across 2026 (`26.2.1` through **`26.12.1`**, released `2026-12-08` with ecosystem packages on `2026-12-14`), ArcadeDB underwent an intense feature, correctness, and security transformation:

1. **Apache-2.0 positioning in a post-BSL/post-Kuzu graph landscape**: Following ArangoDB's BSL 1.1 / 100 GB Community cap, Memgraph's BSL 1.1, FalkorDB's SSPLv1, and KuzuDB's October 2025 archival after Apple's acquisition, ArcadeDB stands out as the only actively developed OSI-approved Apache-2.0 engine combining graph traversal, vector similarity (`JVector 4.0.2`), full-text search, and embeddable JVM/Python deployment in one store ([Knowledge Graph Comparison](https://arcadedb.com/blog/open-source-knowledge-graph-graphrag-databases-compared/), [Neo4j Alternatives 2026](https://arcadedb.com/blog/neo4j-alternatives-in-2026-a-fair-look-at-the-open-source-options/)).
2. **GraphRAG & Real-Time Faceted Search (`26.5.1` → `26.12.1`)**: Added sparse vector indexes + server-side hybrid retrieval + INT8 quantization (`26.5.1`), Cypher 25 `SEARCH` + vector index DDL (`26.11.1`), **vector search on relationships** (`db.index.vector.queryRelationships()` and Cypher `SEARCH r IN (VECTOR INDEX ...)`, `#12570`) and **SQL `FACETS`** backed by a new `COLUMNAR` index (`#10355`) returning exact facet counts alongside `WHERE`, full-text, or vector queries in one round-trip (`26.12.1`) ([26.12.1 Release](https://arcadedb.com/blog/arcadedb-26-12-1/)).
3. **Aggressive Correctness, Raft HA & Crash-Safety Hardening (`26.6.1`–`26.12.1`)**: Passed 34/34 _in-house_ Jepsen tests on its Raft HA stack (`2026-04-28`), closed ~300 HA issues and lost-update bugs in `26.10.1` (1,615 issues/PRs closed), added statement-level savepoints (up to 100k entries) and **Jepsen LazyFS**-validated torn-page crash recovery in `26.11.1`, and closed 2,547 issues/PRs in `26.12.1`.
4. **188 Security Fixes in `26.12.1` (Anthropic OSS Scanner) & One-Way Upgrade**: `26.12.1` patched **188 security issues** (177 reported by Anthropic's OSS Scanner), including **3 critical privilege-escalation / host-file-write vulnerabilities** in `vector.sparseNeighbors` and Gremlin `iterate`/`io()` bytecode paths, while introducing a **one-way on-disk format upgrade** (`#12234`, `fixedWidthFloatArrays = true`) that prevents `26.8.1`–`26.11.x` from reopening upgraded databases ([26.12.1 Release](https://arcadedb.com/blog/arcadedb-26-12-1/)).
5. **Hard Architectural Boundary — Single-Machine Graph Ceiling**: ArcadeDB **does not horizontally shard a single graph across machines**. Raft HA replicates the full dataset for availability and failover; graphs exceeding single-node RAM/NVMe capacity still require a multi-shard store such as Google Cloud Spanner Graph, NebulaGraph, or Dgraph.

For **`developing-today/code`** (`atlas`, `fleet`, `launchpad`): ArcadeDB `26.12.1+` is a compelling **Apache-2.0 single-node / 3-node Raft HA candidate** for `atlas` knowledge graphs and GraphRAG prototypes (replacing BSL-encumbered ArangoDB/Memgraph when the graph fits on one NVMe node), **provided** Gremlin/scripting attack surfaces are locked down and `26.12.1+` is treated as the strict security floor. For multi-shard scale, stay on **Google Cloud Spanner Graph**.

---

## 2. Verified 2026 Release Trajectory (`26.2.1` through `26.12.1`)

| Version                 | Release Date               | Verified Technical Highlights                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| :---------------------- | :------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`26.2.1`–`26.3.2`**   | Feb–Mar 2026               | ANTLR SQL parser (vendor claims 75.9% faster than JavaCC); automatic scheduled backups; built-in **MCP server** (including stdio); **Graph OLAP Engine** (CSR encoding, vendor claims up to 462x faster analytics); **GraphBatch** bulk ingestion (vendor claims >1.2M edges/s, 8.39x faster); geospatial & native time series.                                                                                                                                        |
| **`26.5.1`–`26.6.1`**   | May–Jun 2026               | Sparse vector index + server-side hybrid retrieval + INT8 end-to-end quantization (`26.5.1`); end-to-end TLS/SSL for Raft HA clusters + WAL/storage durability hardening (`26.6.1`); official Kubernetes Helm chart for 3-node Raft HA (`2026-05-13`).                                                                                                                                                                                                                 |
| **`26.7.1`–`26.7.3`**   | Jul 2026                   | Raft HA divergence self-recovery, OpenTelemetry tracing, BM25 full-text, ISO GQL alignment (`26.7.1`); **Neo4j Bolt driver certification** (39 nightly scenarios across Java/JS/Python/.NET/Go, 14 versions) + 5 critical security fixes (`26.7.2`); super-node edge-append data-loss fix + 3 security advisories including 2 in MCP transport (`26.7.3`).                                                                                                             |
| **`26.8.1`–`26.9.1`**   | Aug–Sep 2026               | Non-conflicting concurrent page writes, 5x faster safe vertex deletes, LSM bloom filters, 13 advisories (`26.8.1`); 27.6x faster non-stalling backups, 6 advisories (`26.9.1`); native Apache-2.0 Python & TypeScript HTTP/gRPC drivers; **Google MCP Toolbox for Databases** integration; Apache Arrow ADBC via Postgres wire fixes.                                                                                                                                  |
| **`26.10.1`–`26.10.2`** | Oct 2026                   | **`26.10.1`** (`2026-10-05`): 1,615 issues/PRs closed (~300 HA issues, lost-update fixes on growing records, cross-engine equality fixes for `FLOAT`/`DECIMAL`/`DATETIME`/`null`, TLS for Postgres wire, 4 advisories, security-convergence HA readiness gate). **`26.10.2`** (`2026-10-15`): Query admission gate, terminate running queries, 3–7x faster point lookups via plan cache, Raft HA schema replication, native Cypher temporals.                          |
| **`26.11.1`**           | `2026-11-04`               | 887 issues/PRs closed: **statement-level savepoints** (up to 100k entries default), **Jepsen LazyFS** crash-safe torn-page recovery & quarantine, Cypher 25 vector `SEARCH` + vector index DDL, `jvector 4.0.2`, `GraalVM Polyglot 25.4`, Postgres catalog for `psql`/`pgjdbc`/`psqlodbc`, Redis pipelining, Guava `33.7.2-android` (`CVE-2026-102554`).                                                                                                               |
| **`26.12.1`**           | `2026-12-08` (eco `12-14`) | 2,547 issues/PRs closed: **Real-Time Aggregated Facets (`SQL FACETS` + `COLUMNAR` index)**, **vector search on relationships** (`queryRelationships()` + Cypher `SEARCH`), Cypher `db.analyticalView.*`, SQL `CAST`/`::`/`information_schema`/index intersection, **188 security fixes** (3 critical), **one-way on-disk upgrade** (`#12234`), JRE-only Docker image (remote JMX off, Bolt `7687` exposed), Helm chart + `0.5.0` Python/TS/Go drivers + `libarcadedb`. |

---

## 3. Deep Technical Architecture & Trade-Offs

### 3.1 Multi-Model Storage, Graph OLAP & Relationship Vector Search

ArcadeDB stores all six data models over a unified page-based, LSM-indexed storage engine (Java 21+, optional GraalVM native image):

- **Unified Graph + Vector + Full-Text + Facets**: Unlike architectures that stitch Neo4j + Qdrant + Elasticsearch via fragile CDC pipelines, ArcadeDB indexes embeddings natively with **`JVector 4.0.2`** (DiskANN / HNSW with SIMD, INT8/binary quantization, and sparse SPLADE top-K) over the exact same records holding graph vertices and edges. In `26.12.1`, embeddings can live directly on **edges/relationships** (`CREATE VECTOR INDEX ... FOR ()-[r:REVIEWED]-() ON (r.embedding)`), enabling single-query GraphRAG ranking over fact edges rather than just entity nodes ([26.12.1 Release](https://arcadedb.com/blog/arcadedb-26-12-1/)).
- **Real-Time Aggregated Facets (`SQL FACETS`)**: New `COLUMNAR` indexes maintain compact columnar projections of faceted attributes (`TERMS`, `RANGES`, calendar `HISTOGRAM`, graph-backed `HIERARCHY`, `DISTINCT`, `STATS`), allowing one `SELECT ... WHERE ... FACETS ... LIMIT 20` to return paginated rows plus exact facet counts across the entire match set—and automatically accelerating eligible `GROUP BY` queries ([26.12.1 Release](https://arcadedb.com/blog/arcadedb-26-12-1/)).
- **Graph OLAP (`Graph Analytical View`)**: Uses Compressed Sparse Row (CSR) in-memory projections (`db.analyticalView.create/rebuild/drop` + opt-in `arcadedb.gavAutoCreate`) to accelerate analytical graph algorithms without sacrificing OLTP traversal latency.
- **Native Time Series caveats**: Supports InfluxDB line protocol, Prometheus `remote_write`, PromQL, Grafana, and SQL `ts.*` functions in the same DB, **but** since `26.10.2` only millisecond precision is accepted (`PRECISION NANOSECOND` and `PRECISION SECOND` were dropped), time-series `INSERT` returns a record with no `@rid` (breaking ORM wrappers expecting RIDs), and SQL inserts are 50–100x slower than HTTP line protocol ([Time Series Guide](https://arcadedb.com/blog/time-series-line-protocol-promql-grafana/)).

### 3.2 Raft HA, Crash Safety & The Single-Node Sharding Ceiling

- **Raft HA maturation**: `26.10.1`–`26.12.1` overhauled snapshot boundary checks (refusing stale leader snapshots, `#8577`), added a security-convergence readiness gate on node join (`#7819`), replicated schema changes over Raft (`26.10.2`), and added graceful leader hand-off on shutdown (`arcadedb.ha.leaderHandOffOnShutdownTimeoutMs = 10s`, requiring sufficient Kubernetes `terminationGracePeriodSeconds`, `#12240`).
- **Verification nuance**: ArcadeDB published 34/34 passing _in-house_ Jepsen tests (`2026-04-28`) and _in-house_ Jepsen LazyFS power-loss recovery tests (`26.11.1`). While encouraging—and candidly paired with fixing real lost-update bugs in `26.10.1`—these are vendor-run suites, not an independent third-party Jepsen audit.
- **No horizontal graph partitioning**: ArcadeDB explicitly documents that it replicates for HA rather than sharding one graph across nodes.

### 3.3 Security Hardening & Multi-Protocol Attack Surface (`26.12.1`)

Supporting 5 query languages and 7 wire protocols creates a wide authorization surface. `26.12.1`'s **188 security fixes** (177 surfaced via Anthropic's OSS Scanner) underscore both the value of automated auditing and why older releases (`<= 26.11.1`) must not be deployed:

- **3 Critical vulnerabilities fixed in `26.12.1`**:
  1. `vector.sparseNeighbors` skipped permission checks on worker pool threads, enabling **root takeover**.
  2. Gremlin `iterate` instruction bypassed type ACLs and allowed arbitrary **host file writes via `io()`**.
  3. Gremlin session bytecode bypassed type permissions and allowed **host file writes**.
- **Operational hardening in `26.12.1`**: `IMPORT DATABASE` / `LOAD CSV` restricted to `arcadedb.server.security.importAllowedLocalPaths`; JS functions invoked in queries forced read-only (`#14618`); new guardrails (`arcadedb.vectorIndex.maxDimensions = 16384`, `arcadedb.userCodeMaxNesting = 32`, `arcadedb.opencypher.loadCsv.maxRecordLength = 16 MB`); remote JMX disabled by default in Docker.
- **Upgrade caveat**: `26.12.1` is a **one-way on-disk upgrade** (`#12234`) while `arcadedb.serializer.fixedWidthFloatArrays = true`; back up first and do not mix older HA followers expecting full snapshots from a `26.12.1` leader.

---

## 4. Comparison vs. Graph & Multi-Model Siblings (2026)

| Dimension               | **ArcadeDB `26.12.1`**                                                              | **ArangoDB `3.12`–`4.0`**                | **Neo4j `2025–2026`**                     | **Memgraph `3.15`**              | **Google Spanner Graph**                  |
| :---------------------- | :---------------------------------------------------------------------------------- | :--------------------------------------- | :---------------------------------------- | :------------------------------- | :---------------------------------------- |
| **License**             | **Apache-2.0 (forever)**                                                            | BSL 1.1 / 100 GB Community cap           | GPLv3 Community / Enterprise              | BSL 1.1 Community / Enterprise   | Managed GCP (Enterprise tier)             |
| **Query Languages**     | SQL (`FACETS`), Cypher 25 + ISO GQL, Gremlin, GraphQL, MQL                          | Proprietary AQL                          | Cypher 25 + ISO GQL                       | Cypher + MemGQL                  | **ISO GQL + GoogleSQL**                   |
| **Vector + Graph**      | Native `JVector` (nodes & **edges** + sparse/hybrid)                                | RocksDB/FAISS vector                     | Native HNSW                               | Single-store vector              | Native vector KNN/ANN                     |
| **Horizontal Sharding** | **No** (Raft HA replication only)                                                   | Yes (Enterprise)                         | Infinigraph (Enterprise)                  | No (in-memory HA)                | **Yes** (multi-shard TrueTime)            |
| **Runtime / Footprint** | JVM (Java 21+) / GraalVM / embeddable                                               | C++ / RocksDB                            | JVM                                       | C++ (in-memory)                  | Serverless / managed GCP                  |
| **Best Fit**            | License-clean single-node/3-node HA GraphRAG, knowledge graphs, faceted multi-model | Legacy AQL estates paying for Enterprise | Enterprise graph estates with Cypher/PBAC | Sub-ms in-memory real-time graph | Multi-shard global graph + SQL in `atlas` |

Cross-references in this catalog:

- [ArangoDB 3.12 to 4.0.0: BSL 1.1 100 GB Cap & Multi-Model Trade-Offs](./arangodb-312-to-400-2025-2026-v8-foxx-removal-rocksdb-96-vector-indexes-bsl-11-100gb-cap-kube-arangodb-148-and-vs-neo4j-spanner-graph-surrealdb-for-atlas-and-fleet-2026.md)
- [Neo4j 2025–2026 CalVer, Cypher 25, Infinigraph & GQL](./neo4j-2025-2026-calver-cypher-25-infinigraph-property-sharding-gql-pbac-and-cypher-debugger-2026.md)
- [Google Cloud Spanner Graph ISO GQL Multi-Shard Property Graph](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)
- [Memgraph 3.8 to 3.15 C++ Graph DB & MemGQL](./memgraph-38-to-315-2025-2026-cpp-graph-db-supernode-writes-memgql-federation-vector-single-store-and-mcp-server-2026.md)
- [SurrealDB 3.0 to 4.0 Reworked Graph Engine & Surrealism Wasm](./surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md)
- [LadybugDB (Kuzu Successor) & FalkorDB 6.2](./ladybugdb-kuzu-successor-and-falkordb-62-rust-valkey-graph-2026.md)
- [NebulaGraph v3 vs. v5 Enterprise & Multi-Raft Sharding](./nebulagraph-v3-community-vs-v5-enterprise-and-nov-2026-developer-edition-iso-gql-multi-raft-rocksdb-sharding-k8s-operator-and-vs-dgraph-neo4j-spanner-graph-for-atlas-and-fleet-2026.md)
- [Apache AGE 1.6 to 1.8 vs. PostgreSQL 19 SQL/PGQ](./apache-age-16-to-18-2025-2026-pg18-rls-composite-vertex-edge-copy-loader-and-vs-postgresql-19-sql-pgq-spanner-graph-and-neo4j-for-atlas-and-fleet-2026.md)

---

## 5. Concrete Relevance & Actionable Ideas for `developing-today/code`

1. **`atlas` Self-Hosted GraphRAG & Faceted Knowledge Catalog**:
   - ArcadeDB `26.12.1` directly replaces BSL-encumbered ArangoDB/Memgraph for self-hosted `atlas` knowledge graphs that fit on a single NVMe node (replicated across a 3-node Raft HA Helm deployment on Talos Kubernetes + LINSTOR). Relationship vector search (`queryRelationships`) + `SQL FACETS` + Google MCP Toolbox integration collapse three separate services (graph DB + vector DB + search facet index) into one Apache-2.0 engine.
2. **Strict `26.12.1+` Security Floor & Protocol Minimalism on `fleet`**:
   - Never run ArcadeDB `<= 26.11.1` in any multi-user or agent-accessible environment due to the 3 critical ACL-bypass/root-takeover bugs fixed in `26.12.1`.
   - Use ArcadeDB's Custom Package Builder (`26.2.1+`) or explicit server flags to **disable Gremlin, MongoDB, and Redis wire protocols** if only HTTP/gRPC/Bolt + SQL/Cypher are needed, set `readTimeout` alongside `resultSetLimit`, configure `terminationGracePeriodSeconds >= 30s` to accommodate the `10s` Raft leader hand-off timeout, and keep `importAllowedLocalPaths` explicitly empty or jailed.
3. **Know When to Graduate to Spanner Graph or LadybugDB**:
   - For **multi-shard global graphs** beyond one node's NVMe/RAM envelope, use **Google Cloud Spanner Graph**.
   - For **in-process Rust/Wasm/Android embedded graphs** without a JVM, evaluate **LadybugDB** (Kuzu successor) or **Oxigraph** (RDF 1.2) rather than ArcadeDB's JVM engine.

---

## 6. Verification & Primary Sources

- **ArcadeDB `26.12.1` Release Notes (`2026-12-08`)**: [https://arcadedb.com/blog/arcadedb-26-12-1/](https://arcadedb.com/blog/arcadedb-26-12-1/)
- **ArcadeDB `26.11.1` Release Notes (`2026-11-04`)**: [https://arcadedb.com/blog/arcadedb-26-11-1/](https://arcadedb.com/blog/arcadedb-26-11-1/)
- **ArcadeDB `26.10.1` Release Notes (`2026-10-05`)**: [https://arcadedb.com/blog/arcadedb-26-10-1/](https://arcadedb.com/blog/arcadedb-26-10-1/)
- **Time Series in ArcadeDB: Line Protocol, PromQL, Grafana (`2026-11-02`)**: [https://arcadedb.com/blog/time-series-line-protocol-promql-grafana/](https://arcadedb.com/blog/time-series-line-protocol-promql-grafana/)
- **Open Source Knowledge Graph & GraphRAG Databases 2026 (`2026-07-30`)**: [https://arcadedb.com/blog/open-source-knowledge-graph-graphrag-databases-compared/](https://arcadedb.com/blog/open-source-knowledge-graph-graphrag-databases-compared/)
- **Neo4j Alternatives in 2026 (`2026-03-13`)**: [https://arcadedb.com/blog/neo4j-alternatives-in-2026-a-fair-look-at-the-open-source-options/](https://arcadedb.com/blog/neo4j-alternatives-in-2026-a-fair-look-at-the-open-source-options/)
- **ArcadeDB Blog & Release Index (`2025–2026`)**: [https://arcadedb.com/blog/](https://arcadedb.com/blog/)
