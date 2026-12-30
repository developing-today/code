# Multi-Model Operational Databases for GraphRAG: Spanner Graph (ISO GQL) vs. AlloyDB (`pgvector`/ScaNN)

- **Slug**: `spanner-graph-alloydb-multimodel-graphrag`
- **Category**: `topics-concepts`
- **Lane**: `lane-4 (databases-authz-infra)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [AlloyDB AI ScaNN Vector Indexing & Adaptive Filtering](../software-tools/alloydb-scann-adaptive-filtering-pgvector.md)
  - [Graph Sharding (100M to 1B+)](./graph-sharding-100m-to-1b.md)
  - [id-graph-v1 Protocol](../protocols-standards/id-graph-v1.md)
  - [Turso & libSQL](../software-tools/turso-libsql.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)

## 1. Executive Summary & Architectural Shift (2025–2026)

Production agentic retrieval (**GraphRAG**) requires combining three distinct query modalities on live operational data:

1. **Semantic search** (vector nearest-neighbor lookup over embeddings),
2. **Structural traversal** (multi-hop graph expansion over shared entities, permissions, or causal edges), and
3. **Operational ACID reads** (live balances, account status, revocation flags).

Historically, teams glued together a **decoupled three-store pipeline** (OLTP SQL + dedicated vector DB like Pinecone + dedicated graph DB like Neo4j) synchronized via fragile CDC/ETL jobs. By late 2026, Google Cloud's **Spanner Graph** and **AlloyDB AI** illustrate a clear convergence toward **multi-model integrated operational databases** that execute vector similarity, graph traversal, and strongly consistent ACID reads in a single query with zero ETL lag.

## 2. Architecture & Design Trade-offs

### Google Cloud Spanner + Spanner Graph (ISO GQL 39075)

- **Zero-ETL Property Graph Views over Interleaved Tables**: Spanner Graph projects an ISO-standard **GQL (ISO/IEC 39075)** property graph directly over Spanner's ACID relational tables. Parent-child **table interleaving** physically co-locates entity nodes and their incident edges on the same Paxos split, avoiding cross-shard network hops during local neighborhood traversals.
- **Hybrid SQL/GQL + Native Vector Search**: A single query can invoke `K_NEAREST_NEIGHBORS` (ANN/exact vector search) to locate semantic entry nodes, expand multi-hop graph neighborhoods via GQL/Cypher-like `MATCH` clauses, and join live transactional state under TrueTime external consistency.
- **Natural-Language GQL Generation (Nov 18, 2026)**: Google Cloud Spanner added **`QueryData`** support for generating GQL queries from natural-language questions directly against Spanner Graph property graphs (verified in Dec 2026 Spanner release notes).

### AlloyDB / PostgreSQL (`pgvector` + ScaNN)

- **Single-Region Postgres Ergonomics**: For teams without global multi-region TrueTime requirements, AlloyDB (or self-hosted PostgreSQL + `pgvector`) keeps embeddings and operational rows in standard Postgres tables, adding Google's **ScaNN** vector index and **adaptive filtering** (dynamically switching between pre-filtering and post-filtering based on predicate selectivity) plus relational/recursive-CTE or extension-based graph traversals ([see starter draft](../software-tools/alloydb-scann-adaptive-filtering-pgvector.md)).

### Comparative Trade-offs

| Dimension                         | Decoupled Stack (SQL + Vector DB + Graph DB)       | Spanner Graph (Multi-Model Global)                                 | AlloyDB / Postgres + `pgvector`                    |
| :-------------------------------- | :------------------------------------------------- | :----------------------------------------------------------------- | :------------------------------------------------- |
| **Consistency across modalities** | Eventual (CDC/ETL lag; stale revocations possible) | **External consistency** (TrueTime ACID across SQL, Graph, Vector) | Single-node/regional ACID                          |
| **Graph query language**          | Cypher / Gremlin (vendor-specific)                 | **ISO GQL (ISO/IEC 39075)** + SQL interop                          | Recursive SQL CTEs / Apache AGE                    |
| **Global horizontal sharding**    | Manual per store                                   | Automatic split-based horizontal sharding                          | Vertical primary + read replicas                   |
| **Cost & Portability**            | 3x operational/licensing footprint                 | Proprietary GCP managed service (high baseline cost)               | High portability (standard Postgres wire protocol) |

## 3. Failure Modes & Security Considerations

- **Stale Permission Leakage in Decoupled GraphRAG**: In decoupled pipelines, if a user's access is revoked in OLTP SQL while CDC lags by seconds/minutes, the vector/graph store still returns forbidden context chunks—a classic New Enemy / RAG authorization leak. Co-locating ACL edges and embeddings in one ACID transaction eliminates this window.
- **Supernode Fan-Out Explosion**: Even in Spanner Graph, traversing through high-degree hub nodes (e.g., an organization or global tag with 1M+ edges) can trigger cross-split fan-out and latency spikes; queries must enforce explicit hop bounds, edge-type filters, and degree caps.
- **Natural-Language GQL Prompt Injection (`QueryData`)**: Exposing NL-to-GQL generation to untrusted end users without strict row/graph-level authorization boundaries risks exposing schema topology or triggering expensive unbounded traversals.

## 4. Cross-Platform, Edge & Local-First Implications

- **Local/Edge Mirror Pattern (`id` / `Turso` / `SQLite`)**: Spanner Graph is cloud-only, but its **multi-model schema pattern** (single ACID store holding operational rows + vector embeddings + adjacency-list graph tables with zero ETL) translates directly to **Turso / libSQL** (`F32_BLOB` vector indexes + SQLite recursive CTEs) and **DuckDB + DuckPGQ** at the edge.

## 5. Relevance to `developing-today/code` (`id`, `id-graph-v1`, Launchpad, Super, Fleet)

- **Validate `id-graph-v1` Multi-Model Consolidation**: Rather than standing up separate vector and graph databases for `id` or `Super` agent memory, follow the single-store multi-model principle—colocating `id-graph-v1` edges, operational metadata, and vector embeddings inside one ACID engine (Turso/libSQL or PostgreSQL+`pgvector` for self-hosted, Spanner Graph only if global multi-region write scale is ever justified).
- **ISO GQL Alignment**: Designing `id-graph-v1` traversal semantics to map cleanly onto ISO GQL `MATCH` patterns preserves future portability across Spanner Graph, DuckPGQ, and Kùzu/Ladybug without vendor lock-in.

## 6. Primary Citations & Links

- [Google Cloud Spanner Release Notes — `QueryData` NL-to-GQL (Nov 18, 2026)](https://docs.cloud.google.com/spanner/docs/release-notes)
- [Google Cloud Developer Forums — Architect's Guide to GraphRAG: From Decoupled Stacks to Multi-Model Engines (Sep 2026)](https://discuss.google.dev/t/architect-s-guide-to-graphrag-from-decoupled-stacks-to-multi-model-engines/398228)
