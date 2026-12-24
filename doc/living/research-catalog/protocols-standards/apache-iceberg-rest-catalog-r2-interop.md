# Apache Iceberg REST Catalog & Cloudflare R2 Interoperability

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

The **Apache Iceberg REST Catalog** specification standardizes how heterogeneous query engines (DuckDB, Polars, PyIceberg, Spark, Trino, StarRocks, Snowflake) negotiate table metadata, atomic commits, and credential vending over HTTP without coupling to a Hive Metastore or proprietary JVM client. With **Cloudflare Basin Catalog** (formerly R2 Data Catalog) reaching General Availability ([Cloudflare Basin Catalog Docs](https://developers.cloudflare.com/basin-catalog/)), R2 buckets can act as zero-egress Iceberg REST catalog endpoints directly accessible from edge and local analytical engines.

## Research Questions for `r2` Promotion

1. **Authentication & Credential Vending**: Compare static R2 API tokens vs. short-lived vended credentials over the Iceberg REST `/v1/config` and `/v1/namespaces/.../tables/...` endpoints.
2. **Commit Concurrency & Optimistic Locking**: Document conflict retry semantics when multiple writers (e.g., Cloudflare Workers/Pipelines + batch PyIceberg jobs) append snapshots concurrently to Basin Catalog.
3. **Maintenance & Compaction**: Verify automated vs. external compaction, orphan-file expiration, and snapshot retention controls exposed in Basin Catalog.
4. **DuckDB & Polars End-to-End Parity**: Validate read/write/time-travel SQL syntax in DuckDB v1.5/v2.0 and Polars against Basin Catalog.

## Related Catalog Entries

- [DuckDB, DuckPGQ & Cloudflare Basin Catalog](../software-tools/duckdb-duckpgq-iceberg-r2-edge-analytics.md)
- [Declarative Cloudflare + Turso Deployment](../crosscutting/declarative-cf-turso-deploy.md)

## Initial Sources

- [Cloudflare Basin Catalog Documentation](https://developers.cloudflare.com/basin-catalog/)
- [Cloudflare Blog — Introducing R2 Data Catalog (Apr 10, 2025)](https://blog.cloudflare.com/r2-data-catalog-public-beta)
