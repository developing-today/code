# Starter Draft: DuckLake `1.1` vs. R2 Data Catalog Iceberg Decision Guide for `launchpad` & `fleet`

- **Slug**: `ducklake-vs-r2-iceberg-for-launchpad-and-fleet-starter`
- **Category**: Open Table Formats & Analytical Storage
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Article**: [DuckLake `1.0`–`1.1` vs. Apache Iceberg v3 (2026)](./ducklake-10-sql-catalog-vs-apache-iceberg-v3-2026.md)
- **Tracking**: `Refs #20785`

## Decision Matrix Sketch

- **Use DuckLake `1.1` (Postgres/SQLite catalog + R2 Parquet)**: DuckDB-native internal analytics, frequent small commits benefiting from default 10-row Data Inlining, and atomic multi-table updates with zero catalog-operation fees.
- **Use Cloudflare R2 Data Catalog (Apache Iceberg)**: Multi-engine interoperability (Spark, Trino, Snowflake, R2 SQL at \$2.50/TB) where external consumers must query tables without SQL catalog credentials.
