# Apache AGE (`1.6.0`–`1.8.0`, 2025–2026): PG18, Row Level Security, Composite Vertex/Edge Types, `COPY` Loader, and vs. PostgreSQL 19 Native `SQL/PGQ`, Spanner Graph, and Neo4j for `Atlas` and `Fleet`

- **Status**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)
  - [cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
  - [google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)
  - [neo4j-2025-2026-calver-cypher-25-infinigraph-property-sharding-gql-pbac-and-cypher-debugger-2026.md](./neo4j-2025-2026-calver-cypher-25-infinigraph-property-sharding-gql-pbac-and-cypher-debugger-2026.md)
  - [puppygraph-121-zero-etl-graph-on-relational-enforced-ontology-vs-spanner-graph-bigquery-graph-and-native-graphs-2026.md](./puppygraph-121-zero-etl-graph-on-relational-enforced-ontology-vs-spanner-graph-bigquery-graph-and-native-graphs-2026.md)
  - [ladybugdb-kuzu-successor-and-falkordb-62-rust-valkey-graph-2026.md](./ladybugdb-kuzu-successor-and-falkordb-62-rust-valkey-graph-2026.md)

## 1. Executive Summary

**Apache AGE** (A Graph Extension, Apache-2.0, Apache Software Foundation top-level project) embeds an `openCypher` property-graph engine directly inside PostgreSQL (`PG11`–`PG18`), allowing hybrid SQL + Cypher queries within a single ACID transaction boundary, backup pipeline, and connection pool ([apache/age](https://github.com/apache/age)). Between September 2025 and September 2026, AGE shipped three major feature releases—**`1.6.0`** (PG17), **`1.7.0`** (PG18 + Row Level Security + automatic `id` indexes + PostgreSQL `COPY` CSV loader), and **`1.8.0`** (PostgreSQL composite vertex/edge types, batched `COPY` heap inserts, specialized 2/3/4-hop edge-uniqueness checks, `MERGE ... ON CREATE SET / ON MATCH SET`, `reduce()`, and `pg_upgrade` support functions) ([apache/age Releases](https://github.com/apache/age/releases), [Apache AGE Release Notes](https://age.apache.org/release-notes/)).

Simultaneously, **PostgreSQL 19** (Beta 1 released June 4, 2026; GA September 2026) landed native **`SQL/PGQ`** (`ISO/IEC 9075-16`) directly in core PostgreSQL via `CREATE PROPERTY GRAPH` and `GRAPH_TABLE (... MATCH ...)` ([PostgreSQL 19 Beta 1 Announcement](https://www.postgresql.org/about/news/postgresql-19-beta-1-released-3313/), [PostgreSQL 19 Release Notes](https://www.postgresql.org/docs/19/release-19.html)). This splits PostgreSQL graph adoption into two clear tiers:

- **PostgreSQL 19 native `SQL/PGQ`** wins for **read-only, fixed-depth/bounded pattern matching over existing normalized relational tables** with zero extension packaging overhead and full ISO SQL:2023 portability.
- **Apache AGE `1.7.0`–`1.8.0`** remains necessary on PostgreSQL 14–18 (and wherever teams need **read/write `openCypher` mutations** like `MERGE`/`CREATE`/`SET`, schemaless `agtype` property bags, or variable-length path queries not yet covered by initial PG19 `SQL/PGQ`), while **dedicated native graph engines** (Neo4j, Spanner Graph, LadybugDB/FalkorDB) still win on deep multi-hop traversals and graph-algorithm workloads where PostgreSQL join amplification dominates.

## 2. Architecture & 2025–2026 Release Evolution (`1.6.0` -> `1.8.0`)

### Core Storage & Query Execution Model

- **Relational-Backed Graph Storage**: AGE creates a PostgreSQL schema per graph and stores vertices and edges in per-label PostgreSQL heap tables under an `ag_catalog` metadata layer, inheriting PostgreSQL MVCC, WAL replication, PITR, and backup tooling ([apache/age](https://github.com/apache/age), [PuppyGraph AGE vs. Neo4j](https://www.puppygraph.com/learn/apache-age-vs-neo4j)).
- **`agtype` Binary Representation**: Properties and graph entities use `agtype`, a JSONB-derived superset supporting vertex, edge, and path values alongside GIN indexing for property lookups ([PuppyGraph AGE vs. Neo4j](https://www.puppygraph.com/learn/apache-age-vs-neo4j)).
- **Hybrid SQL + openCypher Execution**: `cypher('graph_name', $$ ... $$)` returns a PostgreSQL set-returning result that composes inside standard SQL CTEs, joins, window functions, and views without ETL or dual-write consistency bugs.
- **No Index-Free Adjacency**: Multi-hop traversals compile into PostgreSQL table joins and index scans; traversal cost scales with generated join depth and index lookups rather than O(1) pointer chasing per neighbor ([PuppyGraph AGE vs. Neo4j](https://www.puppygraph.com/learn/apache-age-vs-neo4j)).

### Verified 2025–2026 Milestones

| Release | Date | PG Target | Key Verified Changes |
| :--- | :--- | :--- | :--- |
| **`1.6.0`** | Sep 22, 2025 | PG14–PG17 | Initial PG17 branch (`PG17/v1.6.0-rc0`); modified `agtype` GIN operators (breaking upgrade requirement: drop GIN indexes before running upgrade script and recreate after) ([apache/age Releases](https://github.com/apache/age/releases), [AGE Release Notes](https://age.apache.org/release-notes/)). |
| **`1.7.0`** | Jan 21 – Feb 11, 2026 | PG17–PG18 | Initial PG18 port (`#2251`); **Row Level Security (RLS) support and permission-check fixes (`#2309`)**; automatic indexes on `id` columns (`age--1.6.0--1.7.0.sql` warning: slow on large existing graphs); replaced `libcsv` with PostgreSQL's `COPY` parser (`#2310`); fast edge-uniqueness checks (`#2227`) ([apache/age Releases](https://github.com/apache/age/releases)). |
| **`1.8.0`** | Jul 7 – Sep 2026 (EDB pkg Aug 11, 2026) | PG18 (`master`) | **PostgreSQL composite vertex and edge types** (access IDs/properties without constructing/decoding full `agtype` entities); batched heap inserts with row/byte flush limits and memory reuse in `COPY` loader; specialized edge-uniqueness checks for fixed 2/3/4-hop paths; `MERGE ... ON CREATE SET / ON MATCH SET`; `reduce()` (with outer references `#2448`) and `all()`/`any()`/`none()`/`single()` predicates; `pg_upgrade` support functions (`#2326`); Python driver `skip_load` (`#2366`) and pooled `psycopg` helpers; correctness/crash fixes (`OPTIONAL MATCH` null preservation `#2380`, `CREATE/MERGE/SET` segfault on extra/generated label columns `#2458`, loader OOB reads `#2453`, `toFloatList()` stack overflow `#2451`, read-only replica fixes, Node.js/Python driver security fixes `#2329`/`#2330`) ([apache/age Releases](https://github.com/apache/age/releases), [age/RELEASE](https://github.com/apache/age/blob/master/RELEASE), [EDB AGE Release Notes](https://www.enterprisedb.com/docs/pg_extensions/apache_age/rel_notes/)). |

### Roadmap & Maintenance Cadence

Per the January 2026 maintainer discussion (`apache/age#2305`), AGE is an unpaid volunteer ASF project with limited maintainer bandwidth; work prioritizes `openCypher` coverage, performance, security/bug fixes, and porting to each new PostgreSQL major release only after that PG version stabilizes (PG19 porting is planned once PG19 stabilizes, not simultaneous with PG19 GA) ([apache/age Discussion #2305](https://github.com/apache/age/discussions/2305)).

## 3. Design Trade-Offs, Operational Gotchas & Security Hygiene

### Strengths

1. **Zero Second-Database Tax**: One PostgreSQL cluster (e.g., CloudNativePG `1.30` on Talos) holds relational tables, `pgvector` embeddings, JSONB documents, and property graphs inside one ACID transaction, one PITR stream, and one RBAC/RLS surface.
2. **True Permissive Licensing**: Pure Apache-2.0 under ASF governance—no BSL, AGPL, or Community-vs.-Enterprise feature gating.
3. **1.7.0–1.8.0 Production Maturity Jumps**: Adding PostgreSQL RLS (`#2309`), `pg_upgrade` support functions (`#2326`), composite vertex/edge projections (`1.8.0`), and read-only replica fixes closes several long-standing production blockers.

### Failure Modes & Operational Gotchas

1. **Multi-Hop Join Amplification**: Without index-free adjacency, unconstrained 5+ hop traversals or dense supernode expansions degrade into expensive nested-loop or hash joins in PostgreSQL. Always bound hop depth and index edge `(start_id, end_id)` and vertex `id` / GIN properties.
2. **Per-Session `LOAD 'age'` & `search_path` Friction**: Clients must load `age` (or configure `shared_preload_libraries = 'age'`) and include `ag_catalog` in `search_path`. Non-autocommit drivers (`psycopg3` savepoint gotcha documented in `apache/age` README) must commit catalog DDL writes (`create_graph`, label creation) before other sessions can see them ([apache/age](https://github.com/apache/age)). In `1.8.0`, the Python driver added `skip_load` (`#2366`) for pooled connections where `shared_preload_libraries` is already configured.
3. **Painful Major & Minor Upgrade Mechanics**:
   - `1.5.0 -> 1.6.0` required manually dropping and recreating `agtype` GIN indexes.
   - `1.6.0 -> 1.7.0` automatically builds `id` indexes across existing label tables, which can hold long locks on large graphs.
   - Major PG jumps (e.g., PG17 -> PG18 -> PG19) lag upstream PostgreSQL GA until AGE cuts the branch release; while `1.8.0` added `pg_upgrade` helper functions (`#2326`), operators still must pin PG major versions to AGE's supported matrix (`PG11`–`PG18` as of Dec 2026).
4. **CloudNativePG Extension Packaging**: Running AGE under CloudNativePG `1.29`–`1.30` requires either an OCI Image Catalog extension artifact compiled for the exact PostgreSQL major version (`18`) or a custom image—plus `shared_preload_libraries: ["age"]` in the `Cluster` spec.
5. **Container Scanner False-Positive Triage (`CVE-2025-68121`, `apache/age#2357`)**: Trivy and Docker Scout flagged `apache/age` PG18 images for `CVE-2025-68121` (Go `crypto/tls` session-resumption auth bypass, sometimes misreported as CVSS 10.0 vs. GHSA Moderate 4.8). Maintainer analysis confirmed AGE is pure C/SQL with zero Go code; the flagged binary is `gosu` from the upstream `postgres:18` Docker Library base image, which never calls TLS ([apache/age#2357](https://github.com/apache/age/issues/2357)). Operators using CloudNativePG minimal images (without `gosu`) avoid this noise entirely.

## 4. Comparison: Apache AGE `1.8.0` vs. PostgreSQL 19 `SQL/PGQ` vs. Spanner Graph vs. Neo4j

| Dimension | Apache AGE `1.7.0`–`1.8.0` | PostgreSQL 19 `SQL/PGQ` | Google Cloud Spanner Graph | Neo4j (`2025`–`2026`) |
| :--- | :--- | :--- | :--- | :--- |
| **Deployment Model** | C extension inside PostgreSQL (`PG11`–`PG18`) | Core PostgreSQL 19 (`ISO/IEC 9075-16`), zero extensions | Managed multi-shard distributed cloud DB (Enterprise tier) | Dedicated native graph server / cluster |
| **Storage Engine** | Per-label PG heap tables + `agtype` (JSONB superset) | Read-only views over existing relational PG tables | Globally distributed Spanner tables + graph schema | Native graph store with index-free adjacency |
| **Query Language** | `openCypher` + hybrid SQL CTEs | Standard `CREATE PROPERTY GRAPH` + `GRAPH_TABLE (MATCH ...)` | ISO GQL + GoogleSQL interop | Cypher 25 / ISO GQL alignment |
| **Graph Mutations** | Full Cypher `CREATE`, `MERGE` (`ON CREATE/MATCH SET`), `DELETE` | Read-only graph views; writes go through base SQL tables | SQL DML + graph schema projection | Native Cypher writes + Infinigraph sharding |
| **Deep Multi-Hop & Algorithms** | Join-bound; best for 1–4 hops (`1.8.0` fast 2/3/4-hop checks) | Join-bound; fixed/bounded depth in initial PG19 ([Kynodex PG19 Analysis](https://www.kynodex.com/blog/postgresql-19-is-a-graph-database-now-and-you-dont-need-neo4j)) | Distributed joins + Data Boost graph algorithms | Strongest deep traversals & GDS library |
| **License / Governance** | Apache-2.0 (ASF) | PostgreSQL License | Proprietary managed (GCP) | Dual-licensed (GPLv3 Community / Enterprise) |
| **Wasm / Android / Edge** | Server-side only (PostgreSQL extension; no Wasm/Android embed) | Server-side PG19 (potential future PGlite/Wasm PG19 build) | Cloud API only | Server/Aura API only |

## 5. Cross-Platform, Wasm & Android Implications

- Neither Apache AGE nor core PostgreSQL 19 `SQL/PGQ` targets embedded Android or browser/Wasm runtimes directly; for client-side or embedded graph workloads in `id` or `Atlas` local tools, **LadybugDB (`lbug` Rust / Wasm)** or **Oxigraph (RDF 1.2 / Wasm)** remains the embedded tier.
- On the server side (Talos Linux + CloudNativePG on x86-64 or ARM64), AGE compiles cleanly as a standard C PostgreSQL extension (`PGXS` / `make install`), making Nix-built OCI extension volumes straightforward once pinned to a single PostgreSQL major branch (`PG18`).

## 6. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**:
  - Apache AGE `1.6.0` (Sep 22, 2025, PG17), `1.7.0` (Jan 21 – Feb 11, 2026, PG18 + RLS `#2309` + `COPY` loader `#2310` + `id` indexes), and `1.8.0` (Jul 7, 2026 / Sep 2026 RC & Aug 11, 2026 EDB package: composite vertex/edge types, batched `COPY` inserts, 2/3/4-hop edge-uniqueness checks, `MERGE ON CREATE/MATCH SET`, `reduce()`, `pg_upgrade` helpers `#2326`, driver/crash fixes) ([apache/age Releases](https://github.com/apache/age/releases), [age/RELEASE](https://github.com/apache/age/blob/master/RELEASE), [EDB Docs](https://www.enterprisedb.com/docs/pg_extensions/apache_age/rel_notes/)).
  - PostgreSQL 19 Beta 1 (June 4, 2026) introduced native `SQL/PGQ` (`CREATE PROPERTY GRAPH` / `GRAPH_TABLE`) directly in core PostgreSQL ([PostgreSQL 19 Beta 1 Announcement](https://www.postgresql.org/about/news/postgresql-19-beta-1-released-3313/)).
  - `CVE-2025-68121` alerts on `apache/age` Docker images originate from `gosu` in the upstream `postgres:18` base image, not AGE's C extension ([apache/age#2357](https://github.com/apache/age/issues/2357)).
- **Vendor / Community Claims**:
  - Comparative commentary claiming PostgreSQL 19 `SQL/PGQ` covers "80% of graph use cases" without a second database reflects general engineering opinion rather than a standardized LDBC benchmark ([Kynodex PG19 Analysis](https://www.kynodex.com/blog/postgresql-19-is-a-graph-database-now-and-you-dont-need-neo4j)).
  - Quantitative speedup numbers for AGE `1.8.0`'s composite vertex/edge types and 2/3/4-hop edge-uniqueness checks were not published with standardized LDBC SNB benchmarks in the release notes; local benchmarking is required.
- **Speculation / Open Questions**:
  - When Apache AGE will ship a `PG19` branch (and whether AGE will eventually interoperate with or complement PG19's `CREATE PROPERTY GRAPH` catalog).
  - Exact latency difference between AGE `1.8.0` composite-type 3-hop queries, PG19 `GRAPH_TABLE`, and hand-tuned recursive CTEs on `Atlas` dependency/entity graphs inside CloudNativePG `1.30`.

## 7. Concrete Relevance to `Atlas`, `Fleet`, `Super`, and Talos Homelab

- **`Atlas` (Knowledge & Code Graphs)**:
  - **Relational-First Default (PG19 `SQL/PGQ`)**: For `Atlas` metadata graphs already modeled as normalized PostgreSQL tables (repos, packages, symbols, edges) where queries are 1–4 hop read-only pattern matches, **PostgreSQL 19 native `SQL/PGQ`** eliminates extension upgrade lag and `ag_catalog` friction completely.
  - **When to Use Apache AGE `1.8.0` on PG18**: Choose AGE `1.8.0` on CloudNativePG `1.30` (PG18) only if `Atlas` or `Fleet` needs **schemaless `openCypher` write paths (`MERGE ... ON CREATE/MATCH SET`)**, graph-scoped tenant isolation via **PostgreSQL RLS (`1.7.0+`)**, or variable-length path traversals before migrating to PG19—and stay below 4-hop hot paths unless backed by a dedicated graph engine (Spanner Graph or LadybugDB).
- **`Fleet` & `Super` (CloudNativePG `1.30` on Talos Linux)**:
  - Package AGE `1.8.0` as a Nix-built OCI extension image for CNPG `1.30` `ImageCatalog` (avoiding upstream `postgres:18` `gosu` scanner noise) and set `shared_preload_libraries: ["age"]` so pooled Rust (`sqlx`/`deadpool-postgres`) and Python (`psycopg3` with `skip_load=True`) clients never emit per-connection `LOAD 'age'`.
  - Keep **SpiceDB / OpenFGA** for Zanzibar ReBAC authorization; do **not** use AGE as a replacement for a consistency-token (Zookie/Snap Token) AuthZ engine.
- **Follow-Up Queue & Research Links**:
  - Benchmark **Apache AGE `1.8.0` (PG18)** vs. **PostgreSQL 19 `SQL/PGQ`** vs. **raw SQL recursive CTEs** on a synthetic 1M-edge `Atlas` code-dependency graph (1–4 hops, with and without RLS enabled).
  - Investigate **Permify `1.7.6` (FusionAuth acquisition, Nov 2025; AGPL-3.0 relicensing, May 2025; PostgreSQL MVCC Snap Tokens)** vs. SpiceDB and OpenFGA as a dedicated Lane 4 AuthZ deep dive.
