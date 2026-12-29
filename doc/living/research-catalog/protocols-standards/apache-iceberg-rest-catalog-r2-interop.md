# Apache Iceberg REST Catalog & Cloudflare R2 Interoperability

- **Status**: `r2` (Deep Research Article)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`am-catalog-promotion-124951`)
- **Last Verified**: 2026-12-28
- **Tracking**: Refs #20785

## Executive Summary

The **Apache Iceberg REST Catalog** specification decouples analytical query engines (DuckDB, Polars, PyIceberg, Spark, Trino, StarRocks, Snowflake) from JVM-heavy Hive Metastores by standardizing table discovery, atomic snapshot commits, and short-lived storage credential vending over HTTP/JSON. With **Cloudflare Basin Catalog** (formerly R2 Data Catalog) reaching General Availability in October 2026 ([Cloudflare Basin Catalog Docs](https://developers.cloudflare.com/basin-catalog/)), R2 buckets operate as zero-egress Iceberg REST catalog endpoints with built-in automatic compaction and snapshot expiration.

For the `developing-today` stack, Basin Catalog + R2 enables a lightweight, zero-egress analytical lakehouse tier where edge workers, `Fleet` telemetry pipelines, and local DuckDB/Polars clients share the same ACID tables without running a self-hosted Postgres/Polaris catalog server. The primary operational trade-offs are **proprietary catalog lock-in** (no self-hosted Basin Catalog binary), **coarse token-scoped RBAC** (no per-table or row/column grants in Basin Catalog), and **optimistic concurrency contention** when streaming writers collide with background compaction.

## History & Evolution

1. **Pre-REST Fragmentation (2018–2022)**: Early Iceberg deployments relied on Hive Metastore (HMS), AWS Glue, JDBC catalogs, or Hadoop filesystem catalogs. Every engine needed catalog-specific JVM/native client libraries, making non-JVM engines (DuckDB, Polars, Rust `iceberg-rust`) second-class citizens.
2. **Iceberg REST Catalog Specification (2022–2024)**: The Apache Iceberg community standardized an OpenAPI-defined HTTP protocol (`/v1/config`, `/v1/namespaces`, `/v1/namespaces/{ns}/tables/{table}`) that moves atomic metadata pointer swaps server-side and introduces **credential vending** (`vended-credentials`) so clients do not need long-lived S3 root keys.
3. **Cloudflare R2 Data Catalog Beta to Basin Catalog GA (2025–2026)**: Cloudflare launched R2 Data Catalog in public beta on April 10, 2025 ([Cloudflare Blog](https://blog.cloudflare.com/r2-data-catalog-public-beta)) and graduated it to GA in October 2026 under the **Cloudflare Basin Catalog** brand alongside Basin Pipelines and Basin SQL ([ToolsForData Overview](https://toolsfordata.com/tools/cloudflare-basin-catalog/)).

## Architecture & Protocol Mechanics

### REST Endpoint & Catalog Bootstrap

Cloudflare Basin Catalog exposes an Iceberg REST endpoint per bucket at:

```text
https://catalog.cloudflarestorage.com/<ACCOUNT_ID>/<BUCKET_NAME>
```

A client handshake follows a strict three-phase flow:

1. **Bootstrap (`GET /v1/config?warehouse=<warehouse>`)**: The client authenticates with a Cloudflare Admin Read & Write API token (`Authorization: Bearer <TOKEN>`). The catalog returns endpoint prefixes, supported overrides, and whether `vended-credentials` delegation is enabled.
2. **Table Load & Credential Vending (`GET /v1/namespaces/{ns}/tables/{table}`)**: When `X-Iceberg-Access-Delegation: vended-credentials` is requested, Basin Catalog mints short-lived S3-compatible credentials scoped to the table's R2 prefix. These vended credentials inherit the calling API token's R2 storage permissions ([MotherDuck Iceberg Docs](https://motherduck.com/docs/integrations/file-formats/apache-iceberg/)).
3. **Atomic Commit (`POST /v1/namespaces/{ns}/tables/{table}`)**: Writers upload new Parquet data files and Avro manifest/manifest-list files directly to R2 using the vended credentials, then submit a `CommitTableRequest` containing `requirements` (e.g., `assert-ref-snapshot-id`) and `updates` (e.g., `add-snapshot`, `set-snapshot-ref`) to the REST catalog.

### Optimistic Concurrency Control & Commit Conflicts

Iceberg does not hold table or row locks during write execution. Instead, writers compute and write immutable files in isolation and rely on the REST catalog to execute an atomic Compare-And-Swap (CAS) on the table's current metadata pointer ([Dremio Concurrency Guide](https://www.dremio.com/blog/apache-iceberg-concurrency-commit-conflicts/), [LakeOps Conflict Analysis](https://lakeops.dev/blog/iceberg-commit-conflicts)):

| Isolation Level          | Concurrent Appends (Same Partition)          | Concurrent Deletes/Overwrites (Same Partition) | Typical Workload Fit                           |
| :----------------------- | :------------------------------------------- | :--------------------------------------------- | :--------------------------------------------- |
| `serializable` (default) | Rejected if operation reads target partition | Rejected (`409 Conflict`)                      | Financial/audit rollups, `id` entitlement logs |
| `snapshot`               | Allowed (replayed via retry loop)            | Rejected if overlapping files deleted          | High-frequency `Fleet` telemetry appends       |

Two distinct conflict classes occur in production:

- **Metadata-only conflicts (`current table metadata is outdated`)**: Two writers append to disjoint partitions and race on the metadata pointer. The client refreshes metadata and replays its append automatically up to `commit.retry.num-retries`.
- **Data conflicts (`files were removed by a concurrent operation`)**: A row-level delete, Copy-on-Write (CoW) overwrite, or background compaction deletes files that a concurrent writer depended on. Retrying metadata alone cannot resolve this; the writer must restart or switch to Merge-on-Read (MoR) with scheduled maintenance windows.
- **Ambiguous network drop recovery**: If an HTTP commit request times out after reaching the catalog, clients use `commit.status-check.num-retries` to re-read table metadata and confirm whether the snapshot landed before retrying, preventing duplicate appends.

### End-to-End Engine Parity: DuckDB & Polars

Both **DuckDB** (`1.5.2+` / `2.0`, [DuckDB Iceberg Catalog Docs](https://duckdb.org/docs/2.0/core_extensions/iceberg/catalogs)) and **Polars** (`2.2.0+` with `pip install 'polars[iceberg]'`, [Cloudflare Basin Catalog Polars Docs](https://developers.cloudflare.com/basin-catalog/config-examples/polars/)) attach directly to Basin Catalog using credential vending without separate S3 keys:

```sql
-- DuckDB 1.5.2+ / 2.0: attach Cloudflare Basin Catalog (R2 Data Catalog)
INSTALL iceberg;
LOAD iceberg;
LOAD httpfs;

CREATE SECRET r2_catalog_secret (
    TYPE iceberg,
    TOKEN '<CLOUDFLARE_API_TOKEN>'
);

ATTACH '<WAREHOUSE_NAME>' AS r2_lake (
    TYPE iceberg,
    SECRET r2_catalog_secret,
    URI 'https://catalog.cloudflarestorage.com/<ACCOUNT_ID>/<BUCKET_NAME>'
);

SHOW ALL TABLES;
SELECT * FROM r2_lake.telemetry.events LIMIT 10;
```

```python
# Polars 2.2.0+ via PyIceberg RestCatalog
import polars as pl
from pyiceberg.catalog.rest import RestCatalog

catalog = RestCatalog(
    name="basin",
    warehouse="<WAREHOUSE_NAME>",
    uri="https://catalog.cloudflarestorage.com/<ACCOUNT_ID>/<BUCKET_NAME>",
    token="<CLOUDFLARE_API_TOKEN>",
)
tbl = catalog.load_table("telemetry.events")
df = pl.scan_iceberg(tbl).filter(pl.col("status") == "ok").collect()
```

## Pricing, Maintenance & Comparison

Cloudflare Basin Catalog includes built-in automatic compaction (configurable `64–512 MB` target file sizes) and snapshot expiration per catalog or per table, removing the need to schedule external Spark compaction jobs for small-to-medium tables ([Cloudflare Basin Catalog Docs](https://developers.cloudflare.com/basin-catalog/)).

| Dimension           | Cloudflare Basin Catalog (R2)                                                                  | Apache Polaris (Self-Hosted)              | AWS S3 Tables / Glue               |
| :------------------ | :--------------------------------------------------------------------------------------------- | :---------------------------------------- | :--------------------------------- |
| Hosting model       | Proprietary managed service (no self-hosted binary)                                            | Open-source Apache project (JVM/Postgres) | Proprietary managed AWS service    |
| Catalog free tier   | 1M catalog ops/mo, 10 GB compaction/mo, 1M compacted objects/mo                                | Infra-only (zero license fee)             | Pay-per-request / per-table        |
| Object storage rate | `$0.015/GB-mo` rising to `$0.0185/GB-mo` Jan 1, 2027 (Mar 15, 2027 existing PAYG); `$0` egress | Depends on backing store (R2/S3/MinIO)    | S3 Standard + egress fees          |
| Credential vending  | Yes (inherits calling API token's R2 permissions)                                              | Yes (STS / fine-grained RBAC)             | Yes (IAM / Lake Formation)         |
| Fine-grained RBAC   | Not documented (token-level R2/catalog scope)                                                  | Per-table / catalog roles & OAuth2        | Lake Formation row/column policies |
| Auto compaction     | Built-in (`64–512 MB` targets) + snapshot expiration                                           | External engine required                  | Built-in S3 Tables maintenance     |

_Pricing source_: [Cloudflare Workers/R2 Pricing](https://developers.cloudflare.com/workers/platform/pricing/) (updated Dec 20, 2026) and [ToolsForData Basin Catalog Summary](https://toolsfordata.com/tools/cloudflare-basin-catalog/).

## Failure Modes & Operational Gotchas

1. **Unvalidated Custom Prefix (`__r2_data_catalog`)**: Custom folder prefixes in Basin Catalog must begin with `__r2_data_catalog`, but the prefix is not validated upfront at configuration time and will fail at runtime when tables are written ([Prequel Iceberg Destination Docs](https://docs.prequel.co/export/destinations/iceberg)).
2. **Compaction vs. Streaming Writer Collisions**: Enabling aggressive automatic compaction on a table receiving high-frequency appends or row-level deletes increases `409 Conflict` data collisions. Partition by time/tenant and keep append-only staging tables separate from compacted gold tables.
3. **Coarse Access Control Surface**: Because vended credentials inherit the calling Cloudflare API token's R2 permissions and Basin Catalog docs do not describe per-table grants, row/column masking, or external IdP federation, multi-tenant isolation requires separate buckets/tokens per trust boundary rather than sharing one bucket across untrusted clients.
4. **Iceberg v3 Feature Lag**: Basin Catalog documentation covers Iceberg v2 semantics; teams needing Iceberg v3 deletion vectors or variant types should verify engine/catalog negotiation before assuming support.

## Cross-Platform, Edge & Wasm Implications

- **Zero-JVM Edge & Browser Queries**: Because the REST Catalog speaks plain HTTPS/JSON and vends short-lived S3 credentials, `DuckDB-Wasm` (in browser/Android WebView) or lightweight Rust binaries (`iceberg-rust`) can read Parquet slices directly from R2 over HTTP range requests without a JVM proxy—subject to CORS configuration on the R2 bucket and never embedding an Admin Read & Write token in client-side Wasm.
- **Read-Only Edge Token Broker Pattern**: For browser, Android, or `Launchpad` clients, a thin Cloudflare Worker should authenticate the user via `id`, mint or proxy scoped read-only views (or pre-signed R2 URLs / DuckDB-backed summaries), and keep the Basin Catalog API token strictly server-side.

## Epistemic Status

| Category                         | Claims                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| :------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Verified Facts**               | Basin Catalog reached GA in Oct 2026; endpoint format is `catalog.cloudflarestorage.com/<ACCOUNT_ID>/<BUCKET_NAME>`; custom prefix must start with `__r2_data_catalog`; DuckDB `1.5.2+`/`2.0` (`TYPE iceberg`) and Polars `2.2.0+` (`polars[iceberg]`) support Basin Catalog with credential vending; R2 Standard storage rises from `$0.015` to `$0.0185/GB-mo` on Jan 1, 2027 (Mar 15, 2027 for existing PAYG) with zero egress; Iceberg uses optimistic CAS with `serializable` and `snapshot` isolation levels. |
| **Vendor / Author Claims**       | Cloudflare positions Basin Catalog's built-in `64–512 MB` compaction and `1M ops / 10 GB compaction` free tier as sufficient to eliminate external Spark maintenance for typical edge lakehouses; Dremio and LakeOps recommend Merge-on-Read and short write transactions to minimize commit retry exhaustion.                                                                                                                                                                                                      |
| **Speculation / Open Questions** | Whether Cloudflare will add per-table RBAC, OAuth2/OIDC external IdP federation, or Iceberg v3 deletion vectors to Basin Catalog in 2027; exact sustained commits-per-second ceiling on a single Basin Catalog table before `409` retries cascade under bursty Workers Pipelines ingestion.                                                                                                                                                                                                                         |

## Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Fleet`**: Ideal cold/warm sink for cluster telemetry, CI runner logs, and build artifacts—write append-only Parquet via Workers/PyIceberg into R2 Basin Catalog with zero egress fees, while querying ad hoc from developer laptops with DuckDB.
- **`id`**: Because Basin Catalog lacks per-table RBAC and external IdP federation, `id` must act as the policy enforcement point in front of any multi-tenant analytical API, issuing short-lived brokered queries rather than handing Basin tokens to end users.
- **`Launchpad` & `Super`**: Can surface zero-egress analytics dashboards (usage metrics, patch-series throughput, arcade leaderboards) by querying Basin Catalog snapshots from a backend service or scheduled DuckDB rollup job into SQLite/Turso.
- **`Roc`**: Pure Roc analytical tools or CLI utilities do not need a JVM to consume Iceberg tables; a small Rust/Zig host shim speaking Iceberg REST JSON + Parquet range reads keeps the toolchain lean.

## Related Catalog Entries

- [DuckDB, DuckPGQ & Cloudflare Basin Catalog](../software-tools/duckdb-duckpgq-iceberg-r2-edge-analytics.md)
- [Declarative Cloudflare + Turso Deployment](../crosscutting/declarative-cf-turso-deploy.md)

## Primary Citations

- [Cloudflare Basin Catalog Documentation](https://developers.cloudflare.com/basin-catalog/)
- [Cloudflare Basin Catalog — Polars Integration](https://developers.cloudflare.com/basin-catalog/config-examples/polars/)
- [Cloudflare Blog — Introducing R2 Data Catalog (Apr 10, 2025)](https://blog.cloudflare.com/r2-data-catalog-public-beta)
- [Cloudflare Workers & R2 Pricing](https://developers.cloudflare.com/workers/platform/pricing/)
- [DuckDB 2.0 Docs — Iceberg REST Catalogs](https://duckdb.org/docs/2.0/core_extensions/iceberg/catalogs)
- [MotherDuck Docs — Apache Iceberg & Vended Credentials](https://motherduck.com/docs/integrations/file-formats/apache-iceberg/)
- [Prequel Docs — Iceberg Destination (`__r2_data_catalog` Prefix)](https://docs.prequel.co/export/destinations/iceberg)
- [Dremio — Apache Iceberg Concurrency: Commit Conflicts, Isolation and Retries](https://www.dremio.com/blog/apache-iceberg-concurrency-commit-conflicts/)
- [LakeOps — Apache Iceberg Commit Conflicts: Causes, Prevention, and Recovery](https://lakeops.dev/blog/iceberg-commit-conflicts)
- [ToolsForData — Cloudflare Basin Catalog Overview](https://toolsfordata.com/tools/cloudflare-basin-catalog/)
