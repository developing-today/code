# Paimon 1.0 vs. Iceberg v3 & DuckLake Selection Guide for Launchpad (Starter Draft)

- **Slug**: `paimon-10-vs-iceberg-v3-and-ducklake-selection-guide-for-launchpad-starter`
- **Category**: Analytical Storage & Lakehouse Selection
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Apache Paimon 1.0 (LSM Streaming Lakehouse) vs. Apache Iceberg v3/v4, Hudi 1.0 & DuckLake (2026)](./apache-paimon-10-lsm-streaming-lakehouse-vs-iceberg-v3-hudi-10-and-ducklake-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Document concrete decision thresholds for `launchpad` and `fleet` analytical tables on Cloudflare R2:

1. **Default Path**: Use Apache Iceberg (R2 Data Catalog) for multi-engine analytical tables and DuckLake for lightweight SQL-catalog DuckDB workflows.
2. **Trigger for Paimon 1.0**: Define the CDC upsert-rate threshold where LSM primary-key compaction justifies introducing Paimon + Iceberg v3 readers.
