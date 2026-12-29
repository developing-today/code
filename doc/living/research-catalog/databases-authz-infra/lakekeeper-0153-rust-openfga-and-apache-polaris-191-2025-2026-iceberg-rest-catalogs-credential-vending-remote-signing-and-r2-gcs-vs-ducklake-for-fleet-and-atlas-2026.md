# Lakekeeper `0.15.3` (Rust + OpenFGA) & Apache Polaris `1.9.1` (2025–2026): Iceberg REST Catalogs, Credential Vending, Remote Signing, and R2/GCS vs. DuckLake for `Fleet` and `Atlas`

- **Status:** active (Researched `2026-12-26`; next refresh `2027-06-26`)
- **Lane / Category:** Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Refs:** `#20785`
- **Primary Upstream:** [`lakekeeper/lakekeeper` (`v0.15.3`, Dec 11, 2026)](https://github.com/lakekeeper/lakekeeper/releases), [`lakekeeper/CHANGELOG.md`](https://github.com/lakekeeper/lakekeeper/blob/main/CHANGELOG.md), [Apache Polaris (`1.9.1`, Nov 2026)](https://polaris.apache.org/), [Apache Iceberg Releases (`1.12.0`)](https://iceberg.apache.org/releases/), [Open Lakehouse Wiki (Dec 14, 2026)](https://wiki.openlakehouse.io/wiki/Comparison_of_lakehouse_catalogs)

## 1. Executive Summary & Architectural Signal

In 2025–2026, the open-table format debate settled around **Apache Iceberg (`1.11`–`1.12.0`, v3 spec)**, shifting the real lock-in boundary upward to the **Iceberg REST Catalog (IRC)** control plane ([State of Iceberg Catalogs, Jun 2026](https://dev.to/alexmercedcoder/the-state-of-apache-iceberg-catalogs-in-june-2026-265e)). Modern REST catalogs now govern server-side commit deconflicting, atomic multi-table commits, **REST scan planning** (Iceberg `1.11`), **credential vending** (short-lived table-scoped tokens), and **remote signing** (where compute engines and AI agents never receive storage credentials at all—the catalog pre-signs each file operation).

Two Apache-2.0 self-hosted leaders emerged in 2026 alongside managed Cloudflare R2 Data Catalog and GCP BigLake Metastore:

1. **Lakekeeper (`v0.13.1` Jun 2026 → `v0.15.3` Dec 11, 2026):** a **single-binary Rust** Iceberg REST Catalog (zero JVM/Python) backed by **PostgreSQL**, using **OpenFGA (Zanzibar ReBAC)** + optional OPA bridge for inherited warehouse/namespace/table/view authorization, emitting change events over **NATS** or Kafka, and supporting both credential vending and **S3 remote signing** ([NX1 Comparison](https://www.nx1.io/blog/iceberg-rest-catalog-comparison), [Open Lakehouse Wiki](https://wiki.openlakehouse.io/wiki/Comparison_of_lakehouse_catalogs)).
2. **Apache Polaris (graduated Apache TLP Feb 18, 2026; `1.3.0` Jan 2026 → `1.9.1` late Nov 2026):** a **JVM** Iceberg REST Catalog with monthly releases adding **Cloudflare R2 credential vending (beta in `1.9.0`, Nov 14, 2026)**, **CockroachDB** JDBC persistence (`1.4.0`), DynamoDB persistence beta (`1.9.0`), **OPA** (`1.3.0`) and **Apache Ranger** beta (`1.5.0`) authorization with chain-aware view checks, federation to Hive Metastore/Glue/Iceberg REST (`1.4.0`) and **Google BigQuery metastore** (`1.5.0`), and GA **generic tables** (`1.3.0`, Delta/Hudi/Lance) ([DataLakehouseHub Dec 21, 2026](https://datalakehousehub.com/blog/apache-polaris-ecosystem-2026/)).

For **`developing-today/code`** (`Fleet` on Talos Linux, `Atlas`, and Cloudflare R2 / GCP GCS), **Lakekeeper** aligns almost one-to-one with our stack (Rust binary + CloudNativePG + OpenFGA ReBAC + NATS events), while **Cloudflare R2 Data Catalog** or **DuckLake `1.1`** wins when zero-ops simplicity outweighs fine-grained ReBAC governance.

## 2. Side-by-Side Comparison (Dec 2026 Verified State)

| Dimension                | Lakekeeper (`v0.15.3`, Dec 2026)                                   | Apache Polaris (`1.9.1`, Nov 2026)                                                  | Cloudflare R2 Data Catalog | DuckLake (`1.1`)                                 |
| ------------------------ | ------------------------------------------------------------------ | ----------------------------------------------------------------------------------- | -------------------------- | ------------------------------------------------ |
| **Runtime & License**    | Single Rust binary, Apache-2.0 (commercial Plus edition by Vakamo) | JVM service, Apache-2.0 (Apache TLP Feb 2026)                                       | Managed Cloudflare service | DuckDB SQL catalog extension, MIT                |
| **Metadata Store**       | PostgreSQL (trait-extensible)                                      | Relational JDBC (Postgres, **CockroachDB `1.4+`**), DynamoDB beta (`1.9`)           | Managed R2 internal        | Any ACID SQL DB (Postgres, DuckDB, SQLite/Turso) |
| **AuthZ Model**          | **OpenFGA (Zanzibar ReBAC)** + OPA bridge + OIDC                   | Native RBAC + **OPA (`1.3+`)** + Ranger beta (`1.5+`) + chain-aware views           | Cloudflare API tokens      | Underlying SQL DB grants                         |
| **Credential Security**  | **Credential vending + S3 remote signing**                         | **Credential vending** (S3, GCS, Azure, **R2 beta `1.9.0`**)                        | Managed R2 token           | Engine-side object store credentials             |
| **Federation / Formats** | Iceberg REST (tables & views); no Git branching                    | Iceberg REST + **Generic tables** (Delta/Hudi/Lance) + Glue/HMS/BigQuery federation | Iceberg REST over R2 only  | DuckLake Parquet tables                          |
| **Event Bus / Ops**      | **NATS** or Kafka events; Helm chart; low RAM                      | Policy store for compaction/expiration; JVM footprint                               | Zero-ops managed           | Zero extra server if Postgres already exists     |

## 3. Core Architecture, Standards & Failure Modes

### 3.1 Credential Vending vs. Remote Signing for Untrusted Engines & Agents

- **Credential vending** removes static bucket keys by issuing short-lived, table-scoped storage tokens (S3 STS, GCS downscoped tokens, or Polaris `1.9.0` R2 beta tokens).
- **Remote signing** (supported by Lakekeeper and Project Nessie for S3-compatible stores) goes stricter: the compute engine or AI agent receives **no storage token at all**—the catalog pre-signs each individual file GET/PUT after verifying OpenFGA permissions ([State of Iceberg Catalogs](https://amdatalakehouse.substack.com/p/the-state-of-apache-iceberg-catalogs)). This materially shrinks blast radius for autonomous agent queries.

### 3.2 Operational & Correctness Failure Modes

1. **Tier-1 Blast Radius:** Because every read and write resolves `metadata.json` through the catalog, catalog downtime stalls the entire lakehouse at once (target P99 `< 500 ms` and HA Postgres/CockroachDB backing).
2. **Table Maintenance Gap & Equality Delete Bloat:** A catalog tracks pointers and permissions, not physical table health. Streaming/CDC writers (e.g., Sling `1.6.8` Postgres→Iceberg merges) accumulate equality delete files and tiny Parquet fragments that degrade query latency until periodic compaction and snapshot expiration run ([Sling Postgres→Iceberg Guide](https://slingdata.io/articles/iceberg-from-postgres-sling/)). Lakekeeper's OSS core omits Vakamo's commercial Lakekeeper Plus automated maintenance, requiring external compaction jobs (Spark/DuckDB/Trino or scheduled workers).
3. **Pre-1.0 Churn & Supply-Chain Hygiene:** Lakekeeper remains pre-1.0 (`v0.15.3`) and tracks fast-moving `iceberg-rust` / `parquet` / `kube` dependencies (requiring regular RustSec patch sweeps such as the late-2026 `RUSTSEC-2026-0391`..`0659` update batch in [`lakekeeper/releases`](https://github.com/lakekeeper/lakekeeper/releases)).
4. **Cross-Platform / Wasm Implications:** Iceberg REST Catalog is pure HTTP/JSON, so **Cloudflare Workers, Rust CLI tools, and DuckDB-Wasm** can query catalog metadata directly—making remote signing or short-lived vended credentials cleanly consumable from edge Workers and `Launchpad` without embedding long-lived S3/R2 secrets.

## 4. Concrete Relevance to `Fleet`, `Atlas`, and Cloudflare/GCP

1. **Homelab / `Fleet` (Talos + CloudNativePG + OpenFGA + NATS):** Deploy **Lakekeeper** as a lightweight Rust Pod on Talos backed by **CloudNativePG** (over LINSTOR) and **OpenFGA**, emitting table-commit events into **NATS JetStream** to trigger downstream `Atlas` indexing or compaction workflows.
2. **Zero-Ops Cloudflare Edge (`Launchpad`):** Use **Cloudflare R2 Data Catalog** (or **DuckLake `1.1`** over Postgres/Turso + R2) when running lightweight edge analytics without operating a separate catalog server—knowing that standard Iceberg REST URIs (`rest_uri` + `rest_warehouse`) allow migrating cleanly to self-hosted Lakekeeper or Polaris later without rewriting DuckDB/Sling/Trino clients.
3. **GCP Cross-Cloud Bridge (`Atlas`):** If federating **BigQuery** and GCS tables alongside self-hosted R2/Garage buckets, evaluate **GCP BigLake Metastore** (Iceberg REST GA Nov 2025, credential vending updated Oct 2026) or **Apache Polaris `1.9.1`** (which federates BigQuery metastore + R2 beta credential vending on CockroachDB).

## 5. Related Research Catalog Notes

- [DuckDB 2.0 LTS, Quack Server, and DuckLake 1.1 SQL Lakehouse on Cloudflare R2](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)
- [Cloudflare Durable Objects SQLite and R2 Iceberg](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [OpenFGA 1.15 to Late 2026: Querier AST CVEs, Modular Models, and AuthZEN](./openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026.md)
- [CloudNativePG 1.28–1.30: Lease Failover, Image Catalog, and `CVE-2026-44477`](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
- [Apache Paimon 1.0 LSM Streaming Lakehouse vs. Iceberg v3, Hudi 1.0, and DuckLake](./apache-paimon-10-lsm-streaming-lakehouse-vs-iceberg-v3-hudi-10-and-ducklake-2026.md)
- [Google Cloud BigQuery Graph GA, ISO GQL, Borderless Iceberg, and Spanner Graph Federation](./google-cloud-bigquery-graph-ga-iso-gql-borderless-iceberg-and-spanner-graph-federation-for-atlas-2026.md)
