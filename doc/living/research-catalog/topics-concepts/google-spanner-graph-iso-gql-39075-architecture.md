# Google Cloud Spanner Graph & ISO/IEC 39075 (GQL) Distributed Property Graphs

- **Slug**: `google-spanner-graph-iso-gql-39075-architecture`
- **Category**: `topics-concepts`
- **Lane**: `lane-4` (`databases-authz-infra`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [ISO/IEC 39075 (GQL) Standard & SQL/PGQ Interop](../protocols-standards/iso-gql-39075-graph-query-language.md)
  - [`id-graph-v1` Protocol Specification](../protocols-standards/id-graph-v1.md)
  - [Graph Sharding (100M to 1B+)](./graph-sharding-100m-to-1b.md)
  - [Turso & libSQL](../software-tools/turso-libsql.md)
  - [SpiceDB Materialize & Zanzibar Leopard Precomputed AuthZ](../software-tools/spicedb-materialize-leopard-precomputed-authz.md)

## 1. Executive Summary

**Google Cloud Spanner Graph** brings native property-graph querying directly onto Cloud Spanner's globally distributed, TrueTime-ordered relational storage without requiring an ETL pipeline into a separate graph database. Conforming to both **ISO/IEC 9075-16:2023 (SQL/PGQ)** and **ISO/IEC 39075:2024 (GQL, Edition 1)** ([Spanner Graph and ISO standards](https://docs.cloud.google.com/spanner/docs/graph/iso-standards)), Spanner Graph projects existing relational tables—and as of late 2026, **SQL views** over schemaless JSON tables ([Create a graph from a SQL view](https://docs.cloud.google.com/spanner/docs/graph/graph-with-views-how-to))—into linearly composable `GRAPH ... MATCH` queries that interoperate seamlessly with GoogleSQL.

For `developing-today/code`, Spanner Graph validates a core architectural thesis behind **`id-graph-v1`** and our **graph sharding** strategy: **projecting a property graph onto interleaved/co-located relational primary keys eliminates dual-store synchronization drift while keeping single-hop traversals local to one shard**.

## 2. Architecture & Storage Layout

### Declarative Graph Projection (`CREATE PROPERTY GRAPH`)

Instead of duplicating vertices and edges into a separate engine, Spanner Graph maps relational input tables (or views) via DDL ([Spanner Graph schema overview](https://docs.cloud.google.com/spanner/docs/graph/schema-overview)):

- **Node & Edge Input Tables**: Each row in a `NODE TABLES` entry maps to a graph node identified by its `KEY(...)`; each row in an `EDGE TABLES` entry declares `SOURCE KEY (...) REFERENCES ...` and `DESTINATION KEY (...) REFERENCES ...` plus labels and computed or column-mapped properties.
- **Schemaless + Typed Hybrid**: Spanner Studio supports a two-table schemaless graph model (a `label STRING(MAX)` column plus a `JSON` properties column) that can later be projected into strongly typed graph views via `CREATE VIEW` + `CREATE PROPERTY GRAPH` ([Create a graph from a SQL view](https://docs.cloud.google.com/spanner/docs/graph/graph-with-views-how-to)).
- **Schema Evolution**: Graph schemas update atomically via `CREATE OR REPLACE PROPERTY GRAPH` after underlying `ALTER TABLE` changes ([Create and manage a Spanner Graph schema](https://docs.cloud.google.com/spanner/docs/graph/create-update-drop-schema)).

### Physical Colocation via `INTERLEAVE IN PARENT`

Distributed graph databases typically suffer from network amplification on multi-hop traversals. Spanner Graph mitigates outgoing-edge fanout by interleaving edge tables inside their source node table (`INTERLEAVE IN PARENT Person ON DELETE CASCADE`), physically colocating a node's outgoing adjacency list in the same Paxos split ([Spanner Graph schema overview](https://docs.cloud.google.com/spanner/docs/graph/schema-overview)).

## 3. Spanner Graph vs. Dedicated Graph Engines vs. `id-graph-v1` (SQLite/Turso)

| Dimension            | Google Cloud Spanner Graph                                | Dedicated Graph DB (Neo4j / Kùzu)    | `developing-today/code` (`id-graph-v1` on SQLite/Turso)            |
| -------------------- | --------------------------------------------------------- | ------------------------------------ | ------------------------------------------------------------------ |
| **Query Language**   | ISO GQL (39075:2024) + SQL/PGQ (9075-16:2023) + GoogleSQL | Cypher / OpenCypher                  | SQL + recursive CTEs / typed graph API                             |
| **Storage Model**    | Interleaved relational tables in distributed Paxos splits | Index-free adjacency or columnar CSR | Co-located B-tree / `WITHOUT ROWID` composite PK `(src, rel, dst)` |
| **Consistency**      | External consistency (TrueTime) across relational + graph | Single-cluster causal / Raft         | Single-writer WAL / Turso MVCC per tenant shard                    |
| **Multi-Edge Keys**  | Requires explicit extra key column for parallel edges     | Native edge IDs                      | Composite PK `(src, rel, dst, edge_id)`                            |
| **Operational Cost** | Managed cloud spend; zero ETL drift                       | Separate cluster + CDC sync pipeline | Ultra-low edge cost; embedded/Wasm friendly                        |

## 4. Failure Modes & Design Trade-Offs

1. **Supernode & Cross-Split Fanout**: Interleaving colocates _outgoing_ edges with the source node, so forward 1-hop reads stay local—but _incoming_ edge traversals (without a reverse secondary index) or unbounded variable-length paths across millions of splits still trigger distributed scatter-gather joins.
2. **Parallel Edge Key Trap**: By default, Spanner Graph identifies an edge by `(source_key, destination_key)`, which permits only one edge per `(src, dst)` pair unless an explicit distinguishing property is added to the edge's `KEY` clause ([Create and manage a Spanner Graph schema visually](https://docs.cloud.google.com/spanner/docs/graph/create-update-drop-schema-visually)).
3. **View Uniqueness Validation**: Building graphs over arbitrary SQL views requires either conforming to Spanner's provably unique view patterns or opting into `OPTIONS (validate_element_key_uniqueness = false)`, shifting duplicate-element responsibility onto the schema author.

## 5. Cross-Platform, Wasm & Edge Implications

- **Zero Local Emulator Parity for TrueTime**: While Spanner's open-source emulator supports local development, edge/Wasm apps (Cloudflare Workers, mobile Android, local-first clients) cannot embed Spanner directly.
- **Portable Pattern — SQL + GQL Projection**: Adopting Spanner's two-table interleaved adjacency layout (`nodes(id, label, props_json)` + `edges(src_id, edge_label, dst_id, edge_id, props_json)` with `WITHOUT ROWID` in SQLite/libSQL) gives `id-graph-v1` the exact same source-node physical locality on Turso/D1/Wasm today, with a clean migration path to ISO GQL / Spanner Graph if a tenant outgrows single-shard SQLite.

## 6. Concrete Relevance to `developing-today/code`

- **`id-graph-v1` Schema Discipline**: Enforce explicit composite edge keys `(src_id, edge_label, dst_id, edge_id)` so multi-edges work natively without schema rewrites.
- **Relational-First Graph Storage**: Avoid introducing a separate Neo4j/Memgraph cluster for `id` or `Super`; keep graph data in relational tables with source-colocated primary keys and reverse covering indexes, mirroring Spanner Graph's zero-ETL philosophy.
- **Future ISO GQL Compatibility**: Align `id-graph-v1` node/edge label and JSON property conventions with ISO/IEC 39075:2024 so graph queries can be compiled to SQL CTEs locally or executed natively on Spanner Graph at enterprise scale.

## 7. Primary Citations

- Google Cloud Documentation, [Spanner Graph and ISO Standards (ISO/IEC 9075-16:2023 & ISO/IEC 39075:2024)](https://docs.cloud.google.com/spanner/docs/graph/iso-standards)
- Google Cloud Documentation, [Spanner Graph Schema Overview & `INTERLEAVE IN PARENT`](https://docs.cloud.google.com/spanner/docs/graph/schema-overview)
- Google Cloud Documentation, [Create a Graph from a SQL View (Dec 2026)](https://docs.cloud.google.com/spanner/docs/graph/graph-with-views-how-to)
- Google Cloud Documentation, [Create and Manage a Spanner Graph Schema Visually](https://docs.cloud.google.com/spanner/docs/graph/create-update-drop-schema-visually)
- Google Cloud Documentation, [Create and Manage a Spanner Graph Schema Using DDL](https://docs.cloud.google.com/spanner/docs/graph/create-update-drop-schema)
