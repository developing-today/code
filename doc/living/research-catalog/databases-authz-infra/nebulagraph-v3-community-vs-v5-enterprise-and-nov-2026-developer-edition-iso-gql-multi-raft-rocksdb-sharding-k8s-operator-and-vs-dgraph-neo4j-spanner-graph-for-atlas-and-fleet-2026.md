# NebulaGraph `v3.8` Community (Apache 2.0) vs. `v5.0–v5.3` Enterprise (ISO/IEC 39075 GQL) & Nov 2026 Developer Edition: Multi-Raft + RocksDB Sharding, Kubernetes Operator Limits, and Comparison vs. Dgraph, Neo4j Infinigraph & Spanner Graph for Atlas & Fleet (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`research-library-lane4`)
- **Batch**: `research-library-lane4-b176-v1`
- **Status**: Living Research Reference (`2026-12-29`)
- **Program Alignment**: `Atlas`, `Fleet`, `Super`, `id` (`Refs #20785`)
- **Related Catalog Entries**:
  - [Dgraph `v25.3`–`v25.5.2`: Istari Stewardship, Predicate Sharding & Security Advisories](./dgraph-v253-to-v2552-2025-2026-istari-stewardship-predicate-sharding-cve-2026-40173-54061-142181-and-vs-neo4j-memgraph-spanner-graph-for-atlas-2026.md)
  - [Neo4j (`2025–2026`): CalVer, Cypher 25, Infinigraph Property Sharding, GQL & PBAC](./neo4j-2025-2026-calver-cypher-25-infinigraph-property-sharding-gql-pbac-and-cypher-debugger-2026.md)
  - [Memgraph `3.8`–`3.15`: C++ Graph DB, Supernode Writes, MemGQL Federation & MCP Server](./memgraph-38-to-315-2025-2026-cpp-graph-db-supernode-writes-memgql-federation-vector-single-store-and-mcp-server-2026.md)
  - [Apache AGE `1.6`–`1.8` vs. PostgreSQL 19 SQL/PGQ, Spanner Graph & Neo4j](./apache-age-16-to-18-2025-2026-pg18-rls-composite-vertex-edge-copy-loader-and-vs-postgresql-19-sql-pgq-spanner-graph-and-neo4j-for-atlas-and-fleet-2026.md)
  - [Google Cloud BigQuery Graph GA, ISO GQL, Borderless Iceberg & Spanner Graph Federation](./google-cloud-bigquery-graph-ga-iso-gql-borderless-iceberg-and-spanner-graph-federation-for-atlas-2026.md)
  - [TypeDB 3: Rust Polymorphic Graph, TypeQL 3, RocksDB & MPL-2.0](./typedb-3-2025-2026-rust-polymorphic-graph-typeql-3-rocksdb-vectors-and-mpl2-2026.md)
  - [PuppyGraph `1.21` Zero-ETL Graph on Relational & Enforced Ontology](./puppygraph-121-zero-etl-graph-on-relational-enforced-ontology-vs-spanner-graph-bigquery-graph-and-native-graphs-2026.md)

---

## 1. Executive Verdict & The 2026 Community-vs-Enterprise Fault Line

**NebulaGraph** (by vesoft inc.) is a C++ shared-nothing distributed property-graph database separating stateless query execution (`graphd`), Multi-Raft + RocksDB storage (`storaged`), and Raft-replicated metadata (`metad`). Unlike single-primary graph engines, it hash-partitions vertices and writes horizontally across storage nodes, targeting multi-terabyte to 200 TB graphs ([NebulaGraph Enterprise v5.0 Preview](https://nebula-graph.io/posts/technical-preview-of-nebulagraph-enterprise-v5.0)).

However, any 2026 architecture decision for **Atlas** or **Fleet** must account for a **hard product and licensing split**:

| Edition                                                  | Codebase / Query Language                                            | License & Production Terms                                                                                                    | Key Technical Capabilities & Hard Limits                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| :------------------------------------------------------- | :------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **NebulaGraph Community (`v3.x`, e.g., `3.8.0`)**        | Open-source C++ (`vesoft-inc/nebula`); `nGQL` + partial openCypher 9 | **Apache 2.0** ([GitHub repo](https://github.com/vesoft-inc/nebula); Commons Clause was used earlier in archived `v2.5` repo) | Multi-Raft + RocksDB sharding, RBAC, `SINGLE SHORTEST PATH`, `INNER JOIN`. **Missing**: native ISO GQL, in-DB graph algorithms (requires external Spark `NebulaGraph Algorithm`), and **Kubernetes Operator cluster scaling** (Enterprise-only).                                                                                                                                                                                                                                                |
| **NebulaGraph Enterprise (`v5.0`–`v5.3`, Jul 2026)**     | Closed-source Enterprise kernel; **native ISO/IEC 39075 GQL**        | Commercial Enterprise license                                                                                                 | Native GQL catalog/schema, Graph Projection, `SubGraph` extraction & horizontal aggregations for GraphRAG, **Dry Run mode** for AI-agent GQL validation, multi-level property-level RBAC, vectorized engine, in-DB algorithms ([v5.0 GA](https://medium.com/@nebulagraph/announcing-the-general-availability-of-nebulagraph-enterprise-v5-0-4c25d25de66e), [v5.3 Release](https://nebula-graph.io/posts/nebulagraph-enterprise-v5.3-graph-native-intelligence-for-the-ontology-driven-ai-era)). |
| **NebulaGraph Database Developer Edition (Nov 6, 2026)** | Built on Enterprise `v5.x` (**ISO GQL**)                             | Free for dev/CI/CD only; **production deployment prohibited**                                                                 | Strictly capped at **1 host, 1 replica per partition, 1 GB max data**, no HA, no sharding, no cluster sync ([Nov 6, 2026 Announcement](https://nebula-graph.io/posts/nebulagraph-database-developer-edition-is-now-available-built-for-development-and-testing)).                                                                                                                                                                                                                               |

**Bottom-line fit for `developing-today` (`Atlas` / `Fleet`)**: Do **not** adopt NebulaGraph Community `v3.8` expecting ISO GQL, automated Kubernetes Operator scaling, or `v5.x` performance—those are exclusively inside proprietary Enterprise `v5.x`. For self-hosted Talos/Fleet deployments under permissive FOSS licenses, **Apache AGE / PostgreSQL**, **LadybugDB / TypeDB 3**, or managed **Spanner Graph / BigQuery Graph** remain stronger defaults unless Atlas exceeds multi-terabyte write-heavy graph sharding and budgets for Enterprise `v5.x`.

---

## 2. Architecture: Compute/Storage Separation & Multi-Raft RocksDB

### 2.1 Three-Tier Shared-Nothing Topology

As documented in [NebulaGraph's Storage Engine Overview](https://nebula-graph.io/posts/nebula-graph-storage-engine-overview), [Storage Design Manual](https://docs.nebula-graph.io/1.2.0/manual-EN/1.overview/3.design-and-architecture/2.storage-design/), and [PuppyGraph's 2026 NebulaGraph Analysis](https://www.puppygraph.com/blog/nebula-graph-vs-neo4j):

1. **`graphd` (Stateless Query Layer)**: Parses `nGQL` (`v3.x`) or ISO GQL (`v5.x`), runs rule-based optimizations (RBO) with graph-native operators (e.g., BFS alongside relational joins), and scatters/gathers RPCs to `storaged` nodes. Scales horizontally independently of storage.
2. **`storaged` (Sharded Multi-Raft Storage Layer)**: Each storage node runs local **RocksDB** instances behind a pluggable `KVStore/KVEngine.h` C++ interface (supporting multiple local NVMe/disk directories for parallel I/O). Vertices and their **outgoing edges are co-located in the same hash-sharded partition** (hashed by vertex ID) to minimize cross-node hops for 1-hop expansions.
3. **`metad` (Metadata & Supercluster Coordinator)**: Raft-replicated metadata service storing schemas, partition maps, leader locations, and user/RBAC metadata. In `v5.x`, a single `metad` service can coordinate multiple isolated clusters ("supercluster").

### 2.2 Multi-Raft Engineering Details & Operational Trade-offs

NebulaGraph maps **each partition to an independent Raft group** (typically 3 replicas):

- **Shared transport & thread pools**: Running thousands of Raft groups requires sharing both the RPC transport layer and worker thread pools; otherwise connection overhead and thread context switching saturate CPU.
- **Partition-count ceiling**: Each Raft group maintains its own state and WAL. Over-partitioning a moderate-TPS cluster destroys WAL batching efficiency (e.g., `10,000 TPS` across `>10,000` partitions collapses to `~1 TPS/partition`, negating batching).
- **CAS WAL serialization**: Lock-free Compare-And-Swap (`CAS`) operations are serialized through the partition WAL; batches containing multiple CAS entries must be split into smaller serial subgroups, reducing write throughput under hot-vertex contention.
- **Learner replicas & leader transfer**: Adding a new `storaged` node joins Raft groups as a non-voting **Learner** first so lengthy snapshot/log catch-up cannot degrade quorum HA. Rebalancing (`BALANCE DATA` / `BALANCE LEADER`) streams partition snapshots across the network and transfers leadership via Raft commit + follower election — **not instantaneous** like cloud-separated storage.
- **Graph Spaces (Multi-Tenancy)**: Physically isolate schemas, partition counts, and replica factors at the storage layer within one cluster, but **cross-space queries are impossible**.

---

## 3. Enterprise `v5.0`–`v5.3` (2024–2026) & AI/GraphRAG Capabilities

_(Distinguishing verified facts from vendor benchmark claims below.)_

- **Native ISO/IEC 39075 GQL (`v5.0` GA, Nov 2024)**: Full architectural rewrite of catalog, schema, and query planner around ISO GQL rather than syntactic translation from Cypher. Vendor claims an average **3.01× speedup** (`1.01×–6.43×`) and **~90% lower memory overhead** on the LDBC SNB Interactive benchmark vs. prior NebulaGraph Enterprise ([v5.0 GA post](https://medium.com/@nebulagraph/announcing-the-general-availability-of-nebulagraph-enterprise-v5-0-4c25d25de66e)) — treat as **vendor-reported**, unverified independently on Atlas workloads.
- **`v5.3` Ontology & GraphRAG Enhancements (Jul 6, 2026)**:
  - **`SubGraph` extraction & horizontal aggregations**: Extracts localized entity neighborhoods and computes counts/sums/averages directly inside GQL queries for GraphRAG context windows ([v5.3 announcement](https://nebula-graph.io/posts/nebulagraph-enterprise-v5.3-graph-native-intelligence-for-the-ontology-driven-ai-era)).
  - **Dry Run Mode for AI Agents**: Validates GQL syntax, execution plans, and estimated data impact without executing mutations or runaway traversals — a strong safety pattern worth adopting in **Atlas** and **Fleet** MCP/agent query gateways regardless of underlying DB.
  - **Vendor-reported `v5.3` gains**: Claims average **2.2×** graph computation speedup and **1.87×** graph query speedup over earlier `v5.x`.
- **Fine-Grained Multi-Level RBAC**: Hierarchical permissions across service group → schema → graph type/graph → node/edge type → **property level** (Enterprise `v5.x`).
- **NebulaGraph Analytics (Dec 2026)**: Positioned as a standalone distributed graph compute engine decoupled from the core database ([Dec 17, 2026 post](https://nebula-graph.io/posts/best-graph-analytics-platforms-for-production)).

---

## 4. Failure Modes, Security & Kubernetes / Talos Linux Caveats

1. **Kubernetes Operator Enterprise Paywall**: [NebulaGraph Operator](https://docs.nebula-graph.io/3.4.4/nebula-operator/1.introduction-to-nebula-operator/) manages `StatefulSet`, `Service`, `ConfigMap`, S3 backups, dynamic PV expansion, local PVs, admission control, and leader-transfer-aware rolling updates (`3.8.0` docs). **Critical limitation**: automated cluster **scaling via NebulaGraph Operator is restricted to Enterprise Edition** and is not supported for Community Edition.
2. **Multi-Hop Cross-Partition Network Fan-Out**: Hash-sharding by vertex ID co-locates 1-hop outgoing edges, but 3–5 hop traversals inevitably bounce across multiple `storaged` nodes, adding network RTT compared to single-node index-free adjacency engines (Neo4j / Memgraph) — reflected in [2026 independent comparisons](https://faun.dev/toolbox/nebulagraph-vs-neo4j/) where Neo4j still leads on deep multi-hop latency while NebulaGraph leads on horizontal write scale.
3. **Strict Schema Enforcement (`v3.3+`)**: Since `v3.3.0`, tagless vertices are disallowed by default ([NebulaGraph Manual](https://docs.nebula-graph.io/3.5.0/pdf/NebulaGraph-EN.pdf)). Strong typing aids predicate pushdown to RocksDB, but adds migration friction compared to schemaless Neo4j/Memgraph prototypes.
4. **Operational Footprint on Talos/Homelab**: Running separate `metad` (3 pods), `storaged` (3+ pods with local NVMe or LINSTOR PVCs), and `graphd` (2+ pods) imposes a heavier memory/CPU baseline than embedded or PostgreSQL-backed graph layers.
5. **Cross-Platform / Wasm / Android Implications**: NebulaGraph is a server-side C++ distributed cluster (`x86_64`/Linux focus). It has **no Wasm or embedded Android runtime** — unlike **LadybugDB** (Wasm/Rust embedded) or **Turso/SQLite**. Mobile or browser clients (`id`, `Launchpad`) must talk through an authenticated API/gateway (e.g., Rust service behind Envoy/Cloudflare Access).

---

## 5. Head-to-Head Comparison for Atlas & Fleet (2026)

| Dimension               | NebulaGraph `v3.8` (OSS)                           | NebulaGraph `v5.3` (Ent.)                               | Dgraph `v25.5`                       | Neo4j (`2025–2026` + Infinigraph)                  | Spanner Graph (GCP)                               |
| :---------------------- | :------------------------------------------------- | :------------------------------------------------------ | :----------------------------------- | :------------------------------------------------- | :------------------------------------------------ |
| **License / Model**     | Apache 2.0                                         | Proprietary Commercial (Dev Ed: 1 GB / 1 host non-prod) | Apache 2.0 (Istari)                  | GPLv3 (Comm.) / Commercial (Ent. + Infinigraph)    | Managed GCP Service                               |
| **Query Standard**      | `nGQL` + partial openCypher 9                      | **Native ISO/IEC 39075 GQL**                            | GraphQL± / DQL                       | Cypher 25 + GQL                                    | **ISO GQL** + GoogleSQL                           |
| **Horizontal Sharding** | Hash by Vertex ID (Multi-Raft + RocksDB)           | Hash by Vertex ID (Multi-Raft + RocksDB)                | Predicate sharding (Zero/Alpha Raft) | Single graph shard + property shards (Infinigraph) | TrueTime multi-shard Paxos                        |
| **K8s / Talos Ops**     | Operator (scaling **disabled** in OSS)             | Full Operator + S3 backup                               | StatefulSet / Helm                   | Helm / Aura                                        | Fully Managed                                     |
| **Best Fit**            | Write-heavy OSS graph if manual scaling acceptable | 10–200 TB enterprise GQL + GraphRAG                     | GraphQL-native distributed graph     | Deep multi-hop traversals & mature GDS ecosystem   | Zero-ops global scale + BigQuery Graph federation |

---

## 6. Actionable Takeaways for `developing-today` (`Atlas`, `Fleet`, `id`)

1. **Adopt NebulaGraph `v5.3`'s "Dry Run" Pattern in Atlas/Fleet Agent Gateways**: Whether Atlas backs onto **Spanner Graph**, **Apache AGE**, or **TypeDB 3**, expose a mandatory `dry_run` / `EXPLAIN`-plus-cost-cap validation step before executing LLM-generated graph queries so agentic workloads cannot trigger unbounded multi-hop fan-out.
2. **Use Developer Edition Only for ISO GQL Portability Testing**: If **Atlas** standardizes on **ISO/IEC 39075 GQL** (shared with Spanner Graph and BigQuery Graph), NebulaGraph's Nov 2026 Developer Edition (`1 GB` cap, single-container) can serve as a free CI conformance target for GQL queries — never as a production or staging store.
3. **Keep Self-Hosted Talos Graph Workloads on FOSS-Complete Engines**: Avoid deploying NebulaGraph Community `v3.8` on Talos/LINSTOR given the missing Operator scaling and divergence from `v5.x` GQL.

---

## 7. Queued Follow-Up Research Topics (Lane 4 Backlog)

1. **Aserto Topaz (`edge-ds` / BoltDB + OPA) Embedded ReBAC + ABAC AuthZ Engine**: Compare Topaz's sidecar-friendly Zanzibar directory + OPA hybrid against SpiceDB, OpenFGA, and Cedar for `id` and `Fleet`.
2. **Tailscale Kubernetes Operator & Headscale (`2025–2026`) on Talos Linux**: WireGuard mesh ingress/egress and subnet routers vs. Cloudflare Tunnel / Workers VPC Mesh for homelab & Fleet.
3. **TerminusDB (Rust + Prolog Immutable Versioned Graph & WOQL)**: Git-style branching/merging for RDF/graph data vs. Dolt, Oxigraph, and TypeDB 3.

---

## 8. Primary Sources & References

- NebulaGraph (Nov 6, 2026), [_NebulaGraph Database Developer Edition Is Now Available: Built for Development and Testing_](https://nebula-graph.io/posts/nebulagraph-database-developer-edition-is-now-available-built-for-development-and-testing)
- NebulaGraph (Jul 6, 2026), [_NebulaGraph Enterprise v5.3: Graph-Native Intelligence for the Ontology-Driven AI Era_](https://nebula-graph.io/posts/nebulagraph-enterprise-v5.3-graph-native-intelligence-for-the-ontology-driven-ai-era)
- NebulaGraph (Dec 17, 2026), [_Best Graph Analytics Platforms for Production in 2026_](https://nebula-graph.io/posts/best-graph-analytics-platforms-for-production)
- NebulaGraph (Nov 13, 2024), [_Announcing the General Availability of NebulaGraph Enterprise v5.0_](https://medium.com/@nebulagraph/announcing-the-general-availability-of-nebulagraph-enterprise-v5-0-4c25d25de66e)
- NebulaGraph (Jun 19, 2024), [_Technical Preview of NebulaGraph Enterprise v5.0_](https://nebula-graph.io/posts/technical-preview-of-nebulagraph-enterprise-v5.0)
- NebulaGraph Engineering, [_An Introduction to NebulaGraph's Storage Engine_](https://nebula-graph.io/posts/nebula-graph-storage-engine-overview) and [_Storage Design Manual_](https://docs.nebula-graph.io/1.2.0/manual-EN/1.overview/3.design-and-architecture/2.storage-design/)
- NebulaGraph Docs, [_NebulaGraph 3.8.0 Release Notes_](https://docs.nebula-graph.io/3.8.0/20.appendix/release-notes/nebula-comm-release-note/) and [_What is NebulaGraph Operator_](https://docs.nebula-graph.io/3.4.4/nebula-operator/1.introduction-to-nebula-operator/)
- GitHub, [`vesoft-inc/nebula`](https://github.com/vesoft-inc/nebula) (Apache 2.0)
- PuppyGraph (Jan 16, 2026), [_Nebula Graph vs Neo4j: Key Differences & Comparison_](https://www.puppygraph.com/blog/nebula-graph-vs-neo4j)
- FAUN (2026), [_NebulaGraph vs Neo4j: Graph Databases Comparison (2026)_](https://faun.dev/toolbox/nebulagraph-vs-neo4j/)
