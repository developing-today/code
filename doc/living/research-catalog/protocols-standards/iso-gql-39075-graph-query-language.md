# ISO/IEC 39075 (GQL) Standard & SQL/PGQ Interop

- **Slug**: `iso-gql-39075-graph-query-language`
- **Category**: `protocols-standards`
- **Lane**: `lane-4` (`databases-authz-infra`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Google Cloud Spanner Graph & ISO GQL Architecture](../topics-concepts/google-spanner-graph-iso-gql-39075-architecture.md)
  - [`id-graph-v1` Protocol Specification](./id-graph-v1.md)
  - [Graph Sharding (`1M -> 10M -> 100M -> 1B+`)](../topics-concepts/graph-sharding-100m-to-1b.md)
  - [Turso / libSQL](../software-tools/turso-libsql.md)

## 1. Executive Summary & Positioning

Published on April 12, 2024 as the first new ISO database query language standard since SQL (1987), **ISO/IEC 39075:2024 (GQL)** establishes a vendor-neutral, declarative, linearly composable query language for property graphs ([Graph Query Language — Wikipedia](https://en.wikipedia.org/wiki/Graph_Query_Language)). It pairs directly with **ISO/IEC 9075-16:2023 (SQL/PGQ)**—Part 16 of SQL:2023—which embeds read-only property-graph pattern matching directly inside standard SQL via the `GRAPH_TABLE` operator ([Spanner Graph and ISO Standards](https://docs.cloud.google.com/spanner/docs/graph/iso-standards)).

Crucially, both standards share a unified **Graph Pattern Matching Language (GPML)** core. This convergence lets systems like Google Cloud Spanner Graph and DuckDB (`DuckPGQ`) expose property-graph views directly over existing relational tables without ETL duplication, while giving standalone graph engines and embedded protocols like `id-graph-v1` a durable, non-proprietary grammar.

## 2. Historical Evolution & Standardization Lineage

1. **Pre-Standard Fragmentation (2010–2019)**: Property-graph databases fractured across incompatible dialects—Neo4j's Cypher, Oracle's PGQL, TigerGraph's GSQL, Apache TinkerPop Gremlin, and academic G-CORE—making portable tooling and query compilers impossible.
2. **ISO/IEC JTC 1/SC 32 WG3 Convergence (2019–2024)**: The 2019 GQL project proposal unified WG3 around two complementary tracks:
   - **SQL/PGQ (`ISO/IEC 9075-16:2023`)**: Standardized `CREATE PROPERTY GRAPH` over relational tables and `GRAPH_TABLE (pg, MATCH ... COLUMNS (...))` inside SQL `FROM` clauses (`Feature G900`).
   - **GQL (`ISO/IEC 39075:2024`)**: Standardized a full standalone graph language with linear statement composition, graph-native DML (`INSERT`, `SET`, `DELETE`), session/catalog management, and both open and closed graph type schemas (`GG01` / `GG02`).
3. **2024–2026 Implementation Wave**: Commercial engines (Google Cloud Spanner Graph, Neo4j) adopted GPML/GQL subsets, while open-source systems delivered SQL/PGQ extensions (`DuckPGQ` on DuckDB) and standalone Rust ISO/IEC 39075:2024 parsers (`gql-rs`, released by NTUR LAB in 2026).

## 3. Architecture, Data Model & Linear Statement Composition

### 3.1 Property Graph Model & Open vs. Closed Graph Types

- **Elements**: Graphs consist of typed/labeled **nodes (vertices)** and directed or undirected **edges**, each carrying key-value **properties** over standardized scalar/composite value types (minimal conformance requires `STRING`/`VARCHAR`, `BOOLEAN`/`BOOL`, `INTEGER`/`INT`, and `FLOAT`, aligned with Unicode 13.0+ lexical rules).
- **Schema Flexibility (`GG01` vs. `GG02`)**:
  - **Open Graph Types (`GG01`)**: Schemaless or semi-structured graphs allowing arbitrary labels and dynamic JSON-like properties—matching exploratory knowledge graphs and `id` personal vaults.
  - **Closed Graph Types (`GG02`)**: Strictly typed vertex/edge tables with enforced endpoint constraints and property types—matching relational projections like `CREATE PROPERTY GRAPH` in SQL/PGQ and Spanner Graph.

### 3.2 Shared GPML & Linear Composition

Unlike SQL's nested subquery/CTE structure, GQL composes statements linearly top-to-bottom (`MATCH -> FILTER -> LET -> GROUP BY / ORDER BY -> NEXT -> RETURN`), making multi-hop graph pipelines far easier to read and compile:

```sql
-- GQL linear composition example
MATCH (u:Person {id: $user_id})-[e:COLLABORATES_WITH]->{1,3}(peer:Person)
FILTER peer.active = TRUE
LET hops = count(e)
RETURN peer.id, peer.name, hops
ORDER BY hops ASC
LIMIT 25
```

In **SQL/PGQ**, the identical GPML pattern runs inside a relational query via `GRAPH_TABLE`:

```sql
SELECT t.peer_id, t.peer_name
FROM GRAPH_TABLE (
  workspace_graph,
  MATCH (u:Person WHERE u.id = $user_id)-[:COLLABORATES_WITH]->{1,3}(peer:Person)
  COLUMNS (peer.id AS peer_id, peer.name AS peer_name)
) AS t
JOIN billing_accounts b ON b.user_id = t.peer_id;
```

Bounded quantifiers (`->{1,4}`), unbounded Kleene paths (`->*`, `->+`), and shortest-path selectors (`ANY SHORTEST`, `ALL SHORTEST`) are first-class GPML syntax in both standards ([DuckPGQ VLDB 2023 Paper](https://www.vldb.org/pvldb/vol16/p4034-wolde.pdf)).

### 3.3 Mapping GQL Linear Statements to `id-graph-v1` Primitives

| GQL / GPML Construct            | `id-graph-v1` Traversal / Storage Primitive                       | Execution Notes                                                   |
| ------------------------------- | ----------------------------------------------------------------- | ----------------------------------------------------------------- |
| `MATCH (a:Label)`               | Label-prefixed index scan on local SQLite/redb node table         | Uses `(label, node_id)` covering index                            |
| `-[e:REL]->{min,max}`           | Bounded adjacency-list BFS / MS-BFS over CSR or edge index        | Enforce hard hop & visited-node budget to prevent runaway fan-out |
| `FILTER <pred>`                 | Pushdown predicate on node/edge property columns or JSONB extract | Push selective filters _before_ multi-hop expansion               |
| `LET x = <expr>`                | Intermediate binding frame in linear pipeline iterator            | Zero-copy projection over row/binding batches                     |
| `ANY SHORTEST (...)`            | Bidirectional BFS or Multi-Source BFS (MS-BFS)                    | Track predecessor pointers only when `PATH` variable is bound     |
| `RETURN ... ORDER BY ... LIMIT` | Streaming top-K heap / tabular result cursor                      | Compatible with SQLite/Arrow result sets                          |

## 4. Open-Source GQL & SQL/PGQ Parsers & Embedded/Wasm Feasibility

| Project                                                                       | Language                           | Standard Target                                                 | Execution Architecture                                                                                                                        | Wasm / Embedded Feasibility                                                                         |
| ----------------------------------------------------------------------------- | ---------------------------------- | --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| **`DuckPGQ`** ([VLDB 2023](https://www.vldb.org/pvldb/vol16/p4034-wolde.pdf)) | C++ (DuckDB extension)             | ISO SQL/PGQ (`GRAPH_TABLE`, bounded/unbounded paths, `COST(p)`) | Compiles GPML into DuckDB relational algebra + on-the-fly CSR (`create_csr_vertex`/`edge`) + SIMD-friendly MS-BFS / Multi-Source Bellman-Ford | High for desktop/server DuckDB; heavier for browser Wasm (~10+ MB with DuckDB-WASM)                 |
| **`gql-rs`** (NTUR LAB, 2026)                                                 | Rust                               | ISO/IEC 39075:2024 GQL                                          | Parses GQL queries into a strongly typed AST with logical/semantic validation                                                                 | Excellent for `id` / `Roc` / Wasm: pure Rust parser compiles cleanly to `wasm32` and Android UniFFI |
| **Kùzu**                                                                      | C++ (embeddable columnar graph DB) | Cypher + GQL alignment                                          | Disk-based factorized execution, CSR adjacency lists, vectorized joins                                                                        | Embeddable in C++/Python/Node/Wasm, though C++ toolchain adds build weight vs. pure Rust            |
| **MillenniumDB**                                                              | C++                                | Property graphs + RDF + GQL research                            | Worst-case optimal joins (WCOJ / Leapfrog Triejoin) on B+-trees                                                                               | Strong academic reference for cyclic triangle/clique queries; not Rust/Wasm-native                  |

## 5. Failure Modes, Performance Bottlenecks & Trade-Offs

1. **Path Explosion on Unbounded Kleene Patterns (`->*`)**: Without strict path modes (`TRAIL`, `ACYCLIC`, `SIMPLE`) or `ANY SHORTEST` selectors, cyclic graphs cause exponential path enumeration and OOM crashes. Embedded engines must enforce default hop limits and memory budgets.
2. **CSR Construction Overhead for High-Churn Graphs**: DuckPGQ's on-the-fly Compressed Sparse Row (CSR) construction yields vectorized MS-BFS speedups on analytical snapshots, but rebuilding CSR arrays on every OLTP write degrades latency in frequently mutated local-first vaults.
3. **Dialect Drift Across Vendors**: Even compliant systems vary on optional ISO feature packages (e.g., Spanner Graph supports `CREATE PROPERTY GRAPH` aligned with `GG02` and SQL DML rather than standalone GQL `CREATE_GRAPH_TYPE` or graph DML). Targeting a strict **GPML + linear `MATCH/FILTER/RETURN` subset** avoids vendor lock-in.
4. **Cross-Model Join Cardinality Misestimation**: When `GRAPH_TABLE` joins with relational tables, poor cardinality estimates on variable-length paths can trick optimizers into nested-loop explosions ([Towards Cross-Model Efficiency in SQL/PGQ](https://arxiv.org/html/2505.07595v1)).

## 6. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - ISO/IEC 39075:2024 (GQL) was officially published on April 12, 2024; ISO/IEC 9075-16:2023 (SQL/PGQ) is part of SQL:2023 ([Wikipedia GQL](https://en.wikipedia.org/wiki/Graph_Query_Language); [Spanner Graph ISO Docs](https://docs.cloud.google.com/spanner/docs/graph/iso-standards)).
  - Spanner Graph supports both SQL/PGQ (`G900: GRAPH_TABLE`) and GQL GPML/linear statements, using SQL-based DML and `CREATE PROPERTY GRAPH` aligned with `GG02` closed graph types ([Spanner Graph ISO Docs](https://docs.cloud.google.com/spanner/docs/graph/iso-standards)).
  - DuckPGQ (VLDB 2023) extends DuckDB with a SQL/PGQ parser, compiles graph queries into relational algebra + CSR UDFs, and executes shortest-path queries via SIMD-friendly Multi-Source BFS / Bellman-Ford ([DuckPGQ VLDB Paper](https://www.vldb.org/pvldb/vol16/p4034-wolde.pdf)).
  - NTUR LAB released the open-source Rust crate `gql-rs` in 2026 targeting ISO/IEC 39075:2024 AST parsing and semantic checking ([Wikipedia GQL](https://en.wikipedia.org/wiki/Graph_Query_Language)).
- **Vendor / Author Claims**:
  - The DuckPGQ paper reports outperforming tested standalone graph databases on parallel path-finding workloads using MS-BFS UDFs, though performance depends heavily on query batching and read-heavy graph topologies.
- **Speculation & Open Design Items**:
  - Compiling a restricted ISO GQL parser (`gql-rs` or a hand-written recursive-descent GPML subset in Rust) directly into SQLite recursive CTEs + local adjacency-index scans for `id-graph-v1` is architecturally promising, but requires benchmarking against native CSR traversal on 100K–1M edge vaults in Wasm and Android.

## 7. Cross-Platform, Wasm & Android Implications

- **Zero-C++ Rust Parsing**: Using a pure-Rust GQL parser (`gql-rs` or a compact GPML subset crate) avoids C++ cross-compilation friction across `wasm32-unknown-unknown`, Android `aarch64` (16 KB ELF page alignment), iOS, and Linux.
- **Compiled Query Plans at the Edge**: Because GQL statements compose linearly, a browser or Android client can parse and type-check a GQL query locally in microseconds, then execute it either over local SQLite/redb adjacency tables or dispatch the validated AST to a remote `Super`/Spanner backend.

## 8. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` (`id-graph-v1`, `#20785`)**: Adopting a strict ISO/IEC 39075 GPML subset (`MATCH`, `FILTER`, `LET`, bounded `->{1,k}`, `ANY SHORTEST`, `RETURN`) as `id-graph-v1`'s user-facing query syntax gives `id` vaults a future-proof, standards-based graph query language instead of inventing an ad-hoc DSL.
- **`Super`**: Exposing SQL/PGQ-style `GRAPH_TABLE` views over workspace relational entities (documents, backlinks, issues, people) enables unified relational + graph analytics without maintaining a separate graph database cluster.
- **`Fleet`**: Dependency graphs across scheduled tasks, build artifacts, and worker nodes can be queried declaratively via GQL bounded reachability (`MATCH (t:Task)-[:DEPENDS_ON]->{1,5}(dep)`).
- **`Launchpad` & `Roc`**: `Launchpad` catalog relationship queries (capabilities, genres, shared assets) and `Roc` module-dependency analyzers can share the same lightweight Rust GPML parser compiled to native or Wasm.

## 9. Primary Citations

- [Spanner Graph and ISO Standards (`ISO/IEC 9075-16:2023` & `ISO/IEC 39075:2024`) — Google Cloud Docs](https://docs.cloud.google.com/spanner/docs/graph/iso-standards)
- [Graph Query Language (`ISO/IEC 39075:2024`) — Wikipedia](https://en.wikipedia.org/wiki/Graph_Query_Language)
- [DuckPGQ: Bringing SQL/PGQ to DuckDB — Wolde et al., PVLDB Vol. 16 No. 12 (2023)](https://www.vldb.org/pvldb/vol16/p4034-wolde.pdf)
- [Towards Cross-Model Efficiency in SQL/PGQ — arXiv (May 2025)](https://arxiv.org/html/2505.07595v1)
