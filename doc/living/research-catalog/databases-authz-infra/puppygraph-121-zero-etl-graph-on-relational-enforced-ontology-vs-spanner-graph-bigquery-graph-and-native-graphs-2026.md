# PuppyGraph `1.21.0` (2026): Zero-ETL Graph-on-Relational and Enforced Ontology vs. Spanner Graph, BigQuery Graph, and Native Property Graphs for `atlas`

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`lane4-b083`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `atlas` (knowledge/entity graph architecture, AI-agent GraphRAG ontology enforcement), GCP Lakehouse / Spanner Graph / BigQuery Graph, Cloudflare R2 Iceberg tables, and read-only vs. operational graph boundaries
- **Related catalog notes**:
  - [Google Cloud Spanner Graph ISO GQL (2025–2026): Multi-Shard Property Graph, SQL Interop, Vector/Full-Text, and Enterprise Edition Constraints](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)
  - [Spanner Graph Algorithms, Data Boost GQL, and CockroachDB Dec 2026 LTS Refresh](./spanner-graph-algorithms-data-boost-gql-and-cockroachdb-dec-2026-lts-refresh-2026.md)
  - [Neo4j (2025–2026): CalVer, Cypher 25, Infinigraph Property Sharding, GQL, PBAC, and Cypher Debugger](./neo4j-2025-2026-calver-cypher-25-infinigraph-property-sharding-gql-pbac-and-cypher-debugger-2026.md)
  - [Memgraph `3.8` to `3.15` (2025–2026): C++ Graph DB, Supernode Writes, MemGQL Federation, Vector Single-Store, and MCP Server](./memgraph-38-to-315-2025-2026-cpp-graph-db-supernode-writes-memgql-federation-vector-single-store-and-mcp-server-2026.md)
  - [Cloudflare Basin/Pipelines GA, Iceberg Sinks, and `cf` CLI / `cloudflare.config.ts` (2026)](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md)

## Executive Summary

The **graph-on-relational** category — querying existing SQL databases and Iceberg/Delta lakehouses directly as property graphs without ETL pipelines or duplicate RAM-heavy graph clusters — split into two clear camps in 2026 ([gdotv Landscape, May 22, 2026](https://gdotv.com/blog/graph-on-relational-engines-landscape/); [Galaxy Graph DB Guide, Dec 6, 2026](https://www.getgalaxy.io/articles/best-graph-databases-2026)):

1. **Standalone Zero-ETL Overlay Engines (`PuppyGraph 1.21.0`, Nov 25, 2026)**: Connects directly to **Apache Iceberg** (Google Cloud Lakehouse, Microsoft OneLake), **Delta Lake**, **PostgreSQL / AlloyDB**, and **ClickHouse** via a declarative JSON graph-mapping schema (`schema.json`) and executes distributed, vectorized **openCypher** and **Gremlin** traversals with zero data movement. In April–November 2026, PuppyGraph positioned this schema layer as an **Enforced Ontology for AI Agents** — validating every agent/GraphRAG query against the schema before execution and returning structured typo and relationship-direction diagnostics ([PuppyGraph on GCP Lakehouse, Apr 22, 2026](https://www.puppygraph.com/blog/puppygraph-on-google-cloud-lakehouse); [PuppyGraph `1.20.0`/`1.21.0` Releases](https://docs.puppygraph.com/releases/)).
2. **Native ISO GQL / SQL:2023 PGQ Hyperscaler Engines (`Spanner Graph`, `BigQuery Graph`, `Microsoft Fabric Graph`)**: Embed property-graph views directly inside the storage engine using the **ISO GQL** standard (avoiding an external overlay tier), with **BigQuery Graph** demonstrating large-scale analytical graph-on-relational execution and **Spanner Graph** providing transactional SQL + graph reads and writes on one engine ([gdotv](https://gdotv.com/blog/graph-on-relational-engines-landscape/)).

## Architectural Comparison (2026)

| Dimension                  | PuppyGraph (`1.21.0`, Nov 2026)                                                                                                               | Spanner Graph / BigQuery Graph                                                      | Native Property Graphs (`Neo4j` / `Memgraph` / `LadybugDB`)                                                            |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Data Placement & ETL**   | **Zero-ETL overlay** over Iceberg, Delta Lake, Postgres/AlloyDB, ClickHouse (`schema.json` mapping; multiple graph views over one table set)  | **In-engine** graph views over Spanner / BigQuery tables (zero ETL inside GCP)      | Dedicated graph storage; requires ETL/CDC from relational/lakehouse sources                                            |
| **Read vs. Write Model**   | **Strictly read-only analytical engine** — cannot push graph-algorithm outputs (community detection, label propagation) back to source tables | **Spanner Graph**: full OLTP read/write + GQL; **BigQuery Graph**: analytical scale | Full operational read/write; Memgraph & Neo4j optimized for low-latency/deep operational traversals                    |
| **Query Language**         | **openCypher** & **Gremlin** (predating ISO GQL & SQL/PGQ)                                                                                    | **ISO GQL** + SQL interop                                                           | Cypher 25 / ISO GQL convergence (`MemGQL`, Neo4j GQL)                                                                  |
| **AI Agent Guardrails**    | **Enforced Ontology** pre-execution validation + `1.21.0` closest-match label/edge/property typo & direction warnings                         | SQL/GQL schema typing; Spanner Code Graph MCP (`spannercg`)                         | Memgraph MCP server; Fluree (semantic RDF/openCypher alternative) adds per-attribute policy & point-in-time replay     |
| **Licensing & Cost Model** | **Proprietary** ("forever-free" Docker/Developer Edition; paid Enterprise; VPC/GCP Marketplace/AWS AMI)                                       | Managed GCP consumption (Spanner Enterprise / BigQuery)                             | Mixed: Neo4j Community GPLv3 (no clustering/HA; Aura \$0.09–\$0.20/GB/hr); LadybugDB / Oxigraph permissive open source |

_Sources: [gdotv Landscape](https://gdotv.com/blog/graph-on-relational-engines-landscape/), [PuppyGraph Releases `1.20.0`–`1.21.0`](https://docs.puppygraph.com/releases/), [PuppyGraph on GCP Lakehouse](https://www.puppygraph.com/blog/puppygraph-on-google-cloud-lakehouse), [Galaxy Graph DB Comparison](https://www.getgalaxy.io/articles/best-graph-databases-2026), [Fluree Neo4j Alternatives](https://flur.ee/blog/neo4j-alternatives)._

## Design Trade-Offs & Real Failure Modes (`1.20.0`–`1.21.0`)

- **No Write-Back to Source Systems**: Because PuppyGraph does not write back to downstream stores, any workflow that computes graph enrichments (centrality, communities, fraud scores) must still run a separate extraction/materialization job to persist results ([gdotv](https://gdotv.com/blog/graph-on-relational-engines-landscape/)).
- **Cypher Correctness & Type-Coercion Edge Cases**: PuppyGraph's late-2026 release notes (`1.20.0` Nov 18, 2026; `1.21.0` Nov 25, 2026) document subtle semantic bugs only recently fixed:
  - **Breaking `1.21.0` arithmetic change**: `/` and `^` now always return floating-point (`7 / 2` -> `3.5`); integers above $2^{53}$ can lose precision before `toInteger()` truncation, and `LIMIT`/`SKIP` reject bare `/`.
  - **Null/empty-set & `DISTINCT` bugs**: Fixed `collect()` over empty results returning `null` instead of `[]`, `size(collect(DISTINCT x))` undercounting across multi-label/undirected paths, `CASE` coercing heterogeneous branches to strings (conflating `1` and `'1'` in `DISTINCT`), and `OPTIONAL MATCH` null nodes erroneously matching labels.
  - **Metastore staleness (`1.20.0`)**: Dropped Delta Lake tables previously kept serving their last cached snapshot for **up to 24 hours** (tightened to ~1 minute in `1.20.0`), alongside fixes for PostgreSQL boolean column filters and `HugeInt` (128-bit) aggregations ([PuppyGraph Releases](https://docs.puppygraph.com/releases/)).
- **Proprietary Lock-In & Non-GQL Surface**: While PuppyGraph avoids Neo4j's RAM-proportional Aura pricing (\$66–\$146/GB/month), it is a closed-source commercial engine speaking openCypher/Gremlin rather than ISO GQL.

## Cross-Platform, Wasm & Android Implications

- **Server-side analytical tier only**: PuppyGraph is a heavy containerized JVM/native distributed query engine (Docker/VPC/GCP Marketplace) with zero Wasm, embedded, or Android footprint. For local-first/edge graph execution on `id` or browser/mobile `atlas`, embedded Rust/C++ stores (**LadybugDB**, **Oxigraph** Wasm, **SurrealDB**) remain required.

## Concrete Relevance to `developing-today/code` (`atlas`, `fleet`, GCP & Cloudflare Iceberg)

1. **Do Not Adopt PuppyGraph as `atlas`'s Operational Store**: Its read-only constraint, proprietary license, and non-GQL dialect make it a poor fit for `atlas`'s writable operational graph — keep **Spanner Graph** (GCP-managed ISO GQL) and **LadybugDB / SurrealDB / Memgraph** (self-hosted/embedded) as primary graph candidates.
2. **Adopt the "Enforced Ontology + Structured Diagnostic Feedback" Pattern in `atlas` MCP**: PuppyGraph `1.21.0`'s pre-execution ontology validator — rejecting invalid entity/edge labels and returning closest-match typo suggestions and reverse-direction relationship warnings so AI agents self-correct in one turn — is cheap to implement directly inside `atlas`'s MCP/query gateway without adopting PuppyGraph itself.
3. **Evaluate BigQuery Graph (ISO GQL) for GCP Lakehouse / R2 Iceberg Analytics**: When `atlas` or `fleet` needs petabyte-scale read-only graph analytics over Iceberg tables on GCP (spending Google AI Ultra / GCP credits), **BigQuery Graph** delivers native ISO GQL without operating an extra proprietary container tier.

## Verification & Source Classification

- **Verified facts**: PuppyGraph `1.20.0` (Nov 18, 2026) and `1.21.0` (Nov 25, 2026) release notes (`docs.puppygraph.com/releases/`) document floating-point `/` breaking change, `2^53` precision caveat, `collect()`/`DISTINCT`/`CASE`/`OPTIONAL MATCH` fixes, schema typo/direction warnings, Delta Lake 24h->1m drop staleness fix, Postgres boolean filter fix, and `HugeInt` support; PuppyGraph is read-only (no write-back to downstream sources), speaks openCypher/Gremlin (not ISO GQL), integrates with GCP Lakehouse (Iceberg), Microsoft OneLake (Delta/Iceberg), AlloyDB/Postgres, and ClickHouse, and ships a proprietary forever-free Docker/Developer Edition; Neo4j Aura pricing starts at \$0.09/GB/hr (Professional) and \$0.20/GB/hr (Business Critical), with Community Edition GPLv3.
- **Vendor claims**: PuppyGraph's "10-hop neighbors in seconds at petabyte scale" claim is vendor marketing from `puppygraph.com/blog/onelake-graph` without an independent third-party benchmark in retrieved sources.
- **Speculation / synthesis**: Implementing PuppyGraph-style pre-execution ontology enforcement and typo/direction self-correction feedback inside `atlas`'s MCP query gateway.

## Primary Sources

- [PuppyGraph Official Releases (`1.20.0` Nov 18, 2026 & `1.21.0` Nov 25, 2026)](https://docs.puppygraph.com/releases/)
- [PuppyGraph Blog — Announcing PuppyGraph on Google Cloud Lakehouse: Enforced Ontology for AI Agents on Iceberg (Apr 22, 2026)](https://www.puppygraph.com/blog/puppygraph-on-google-cloud-lakehouse)
- [PuppyGraph Blog — Graph Analytics on Microsoft OneLake: Zero ETL (Nov 18, 2025)](https://www.puppygraph.com/blog/onelake-graph)
- [gdotv — A Landscape of the Emerging Graph-on-Relational Category (May 22, 2026)](https://gdotv.com/blog/graph-on-relational-engines-landscape/)
- [Galaxy — Best Graph Databases 2026 Compared by Job and Price (Dec 6, 2026)](https://www.getgalaxy.io/articles/best-graph-databases-2026)
- [Fluree — Neo4j Alternatives in 2026: 6 Graph Databases Compared (Aug 21, 2026)](https://flur.ee/blog/neo4j-alternatives)
