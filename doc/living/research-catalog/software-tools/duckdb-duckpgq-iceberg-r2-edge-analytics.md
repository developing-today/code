# DuckDB, DuckPGQ & Cloudflare Basin Catalog (R2 Iceberg) for Edge & Graph Analytics

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

Modern analytical stacks increasingly decouple storage from compute by pairing embedded columnar engines (**DuckDB**) with open table formats (**Apache Iceberg**) hosted on zero-egress object storage (**Cloudflare R2**). With the General Availability of **Cloudflare Basin Catalog** (formerly **R2 Data Catalog**) and the **DuckPGQ** community extension implementing ISO SQL:2023 SQL/PGQ, teams can run both Iceberg lakehouse analytics and property-graph traversals directly inside a single lightweight process without operating a dedicated graph database cluster or paying cross-cloud egress fees.

## Verified Architecture & Capabilities

### 1. DuckPGQ (SQL/PGQ in DuckDB)

- **Distribution & Maintenance**: Distributed as a DuckDB community extension (`INSTALL duckpgq FROM community; LOAD duckpgq;`), maintained by Daniël ten Wolde in the Database Architectures group at CWI ([DuckDB Community Extensions: duckpgq](https://duckdb.org/community_extensions/extensions/duckpgq), [cwida/duckpgq-extension](https://github.com/cwida/duckpgq-extension), [duckpgq.org](https://duckpgq.org/)). It remains an active research project / work in progress.
- **Composable Grammar Extension (DuckDB v2.0 Compatibility)**: Rather than shipping a patched or vendored SQL parser, DuckPGQ uses DuckDB's composable `GrammarExtension` API. Starting with **DuckDB v2.0**, connections must explicitly activate the grammar extension per session (`SET active_grammar_extensions = ['duckpgq'];`), whereas DuckDB v1.4/v1.5 do not require this setting ([cwida/duckpgq-extension](https://github.com/cwida/duckpgq-extension)).
- **ISO SQL:2023 SQL/PGQ Syntax**: Supports `CREATE PROPERTY GRAPH`, `DROP PROPERTY GRAPH`, `DESCRIBE PROPERTY GRAPH`, `SUMMARIZE PROPERTY GRAPH`, `GRAPH_TABLE(...)` pattern matching, and `ANY SHORTEST` path queries over existing DuckDB relational tables or external Parquet/Iceberg scans.
- **Graph Algorithms & Factorized Joins**: Exposes analytical graph algorithms including PageRank, connected components, clustering coefficient, community detection, weighted shortest paths, k-hop neighborhoods, and graph coloring, alongside experimental factorized join optimizations controlled via `duckpgq_factorized_joins`, `duckpgq_factorized_join_operator`, and `duckpgq_factorized_join_directory` ([DuckDB Community Extensions: duckpgq](https://duckdb.org/community_extensions/extensions/duckpgq)).

### 2. Cloudflare Basin Catalog (formerly R2 Data Catalog)

- **Evolution & GA Status**: Launched in open beta as **R2 Data Catalog** in April 2025 ([Cloudflare Blog: R2 Data Catalog public beta](https://blog.cloudflare.com/r2-data-catalog-public-beta)), gained a dedicated management dashboard in May 2026 ([Cloudflare Changelog, May 28, 2026](https://developers.cloudflare.com/changelog/post/2026-05-28-r2-data-catalog-dashboard/)), and reached **General Availability** under the **Basin Catalog** name by October 2026 ([Cloudflare Basin Catalog Docs](https://developers.cloudflare.com/basin-catalog/)).
- **Managed Apache Iceberg REST Catalog**: Built directly into Cloudflare R2 buckets, providing ACID snapshot isolation, schema evolution, and zero egress fees.
- **Multi-Engine Ecosystem**: Supports native REST catalog connectivity from DuckDB, Polars, PyIceberg, Snowflake, Apache Spark, StarRocks, Trino, and Cloudflare R2 SQL ([Cloudflare Basin Catalog Docs](https://developers.cloudflare.com/basin-catalog/)).

## Operational Pattern: Edge-to-Lakehouse Graph Projections

| Layer                   | Role                                             | Concrete Mechanism                                                                                                                                          |
| ----------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Operational OLTP        | Low-latency writes at the edge                   | Turso/libSQL or Cloudflare Workers D1/DO ([Turso/libSQL](../software-tools/turso-libsql.md), [Cloudflare workerd](../software-tools/cloudflare-workerd.md)) |
| Lakehouse Storage       | Zero-egress immutable Parquet + Iceberg metadata | Cloudflare R2 bucket backed by **Basin Catalog** REST API                                                                                                   |
| Analytical Graph Engine | On-demand SQL/PGQ traversals & centrality        | DuckDB (`ATTACH ... TYPE ICEBERG`) + `duckpgq` property graph views over vertex/edge Iceberg tables                                                         |

### Trade-Offs & Guardrails

- **Read-Heavy OLAP vs. High-Concurrency OLTP**: DuckPGQ excels at batch graph analytics (fraud rings, dependency impact, community detection, centrality) over millions of edges in columnar memory; it does not replace a multi-writer OLTP graph store or sharded operational index ([Graph Sharding 100M to 1B](../topics-concepts/graph-sharding-100m-to-1b.md)).
- **Extension Pinning**: Because DuckPGQ is a research-grade community extension and DuckDB v2.0 changed grammar activation semantics, pin both the DuckDB binary version and `duckpgq` extension build in CI/CD pipelines.
- **Iceberg Compaction**: Small frequent writes to R2 Iceberg tables degrade DuckDB scan performance; rely on Basin Catalog / scheduled compaction jobs to coalesce small Parquet files before running `GRAPH_TABLE` scans.

## Related Catalog Entries

- [Apache Iceberg REST Catalog & R2 Interoperability (Starter Draft)](../protocols-standards/apache-iceberg-rest-catalog-r2-interop.md)
- [ID Graph v1 Protocol](../protocols-standards/id-graph-v1.md)
- [Graph Sharding: 100M to 1B Nodes](../topics-concepts/graph-sharding-100m-to-1b.md)
- [Declarative Cloudflare + Turso Deployment](../crosscutting/declarative-cf-turso-deploy.md)

## Sources

- [DuckDB Community Extensions — duckpgq](https://duckdb.org/community_extensions/extensions/duckpgq)
- [cwida/duckpgq-extension (GitHub)](https://github.com/cwida/duckpgq-extension)
- [DuckPGQ Project Site](https://duckpgq.org/)
- [Cloudflare Basin Catalog Documentation](https://developers.cloudflare.com/basin-catalog/)
- [Cloudflare Changelog — R2 Data Catalog Dashboard (May 28, 2026)](https://developers.cloudflare.com/changelog/post/2026-05-28-r2-data-catalog-dashboard/)
- [Cloudflare Blog — Introducing R2 Data Catalog (Apr 10, 2025)](https://blog.cloudflare.com/r2-data-catalog-public-beta)
