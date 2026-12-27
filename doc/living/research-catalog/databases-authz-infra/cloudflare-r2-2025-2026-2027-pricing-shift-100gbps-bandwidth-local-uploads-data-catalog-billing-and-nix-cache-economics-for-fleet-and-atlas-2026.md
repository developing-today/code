# Cloudflare R2 (2025–2026): 2027 `$0.0185/GB` Pricing Shift, 100 Gbps Bandwidth Tiers, Local Uploads, R2 Data Catalog Billing & Nix Cache Economics for `fleet` and `atlas`

- **Category**: `databases-authz-infra` (Research Library Lane 4)
- **Status**: Completed (`2026-12-27`)
- **Next Refresh**: `2027-06-27`
- **Primary Targets**: `Cloudflare/Nix` (R2 binary cache), `fleet`, `atlas`, `launchpad`, `id`, `super`
- **Related Issues**: `#20785`
- **Related Catalog Articles**:
  - [Cloudflare Basin Pipelines GA & Iceberg Sinks](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md)
  - [Cloudflare Queues (2025–2026) & R2 Event Notifications](./cloudflare-queues-2025-2026-pull-consumers-5k-mps-jurisdictions-64kb-chunk-pricing-and-r2-events-vs-nats-jetstream-and-kafka-for-fleet-and-launchpad-2026.md)
  - [Cloudflare Containers & Sandbox Snapshots](./cloudflare-containers-ctx-container-durable-object-scheduling-snapshots-and-dec-2026-legacy-sunset-2026.md)
  - [SeaweedFS 4.59 vs. Garage 2.6, Ceph RGW & Cloudflare R2 for Nix Cache & Atlas](./seaweedfs-459-vs-garage-26-ceph-rgw-and-cloudflare-r2-for-nix-cache-and-atlas-storage-2026.md)
  - [Garage v2.6 vs. RustFS, VersityGW & Cloudflare R2](./garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md)
  - [SlateDB 0.12–0.18.1 Object-Storage LSM & R2 Economics](./slatedb-012-to-0181-2026-object-storage-lsm-tree-writer-fencing-distributed-compaction-mirror-and-r2-economics-for-fleet-and-id-2026.md)
  - [DuckDB 2.0 LTS & DuckLake 1.1 on Cloudflare R2](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)

## 1. Executive Summary

Between late 2025 and December 2026, Cloudflare R2 evolved from a zero-egress S3-compatible blob store into a tiered, jurisdiction-aware storage and Iceberg data-catalog substrate—accompanied by its **first Standard storage price increase** and explicit account-level bandwidth governance:

1. **Standard storage price shift (`Dec 8, 2026` announcement)**: Effective **January 1, 2027** for new pay-as-you-go subscriptions and **March 15, 2027** for existing pay-as-you-go subscriptions, R2 Standard storage rises **23.3%** from `$0.015 / GB-month` to **`$0.0185 / GB-month`**. Infrequent Access (`$0.01 / GB-month`), Class A/B operation prices, IA retrieval (`$0.01 / GB`), and **zero egress fees** remain unchanged.
2. **Account-wide `100 Gbps` default bandwidth limit (`Dec 1 & Dec 8, 2026`)**: Accounts now have separate `100 Gbps` upload and `100 Gbps` download defaults (throttling or returning `429 Too Many Requests` when exceeded), alongside new **Reserved Bandwidth** (`100 Gbps` dedicated increments) and **Higher Bandwidth Limit** commercial tiers.
3. **Legacy Custom Domain API sunset (`Dec 7, 2026`)**: `/accounts/{account_id}/r2/buckets/{bucket_name}/custom_domains` is deprecated and **stops working June 30, 2027**; all automation (OpenTofu/Terraform, CLI scripts) must migrate to `/domains/custom` with `enabled` and `zoneId`.
4. **R2 Data Catalog (Basin Catalog) billing & automated GC (`Apr–Sep 2026`)**: Billing enabled **August 3, 2026** (`$9.00 / M` catalog ops with `1M` free; compaction `$0.005 / GB` with `10 GB` free + `$2.00 / M` objects with `1M` free). Crucially, automatic snapshot expiration now deletes **unreferenced Iceberg data files** (`Apr 22, 2026`), read-only API tokens enforce least privilege (`Jul 13, 2026`), and manual delete warnings guard against metadata corruption (`Jul 7, 2026`).
5. **Global write latency & migration upgrades (`2026`)**: **Local Uploads** (`Feb 3, 2026` open beta) writes to edge storage near the client and asynchronously replicates while maintaining strong consistency (Cloudflare-reported **up to 75% TTLB reduction** at zero extra fee); **`us` jurisdiction** (`Aug 17, 2026`) adds immutable US data residency; **Sippy** (`Jul 24, 2026`) now supports **Azure Blob Storage** and **any S3-compatible provider**; and **Data Access Logs** (`Sep 4, 2026` GA, billed under Cloudflare Observability from `Dec 1, 2026`) expose bucket operations in Workers Observability.

For `developing-today/code`, existing PAYG R2 accounts keep `$0.015 / GB-month` until **March 15, 2027**, leaving a clear ~11-week window to audit Nix binary cache GC/lifecycle rules, enable **Local Uploads** for multi-region CI pushes, migrate any custom-domain API calls before **June 30, 2027**, and separate hot Standard NARs from cold Infrequent Access snapshots using exact break-even thresholds.

## 2. Pricing Model & Standard vs. Infrequent Access Break-Even Math (2027 Rates)

Verified from [Cloudflare R2 Pricing](https://developers.cloudflare.com/r2/pricing/) and [R2 Changelog (`Dec 8, 2026`)](https://developers.cloudflare.com/changelog/product/r2/):

| Dimension                       | R2 Standard (2027 Rate)                                               | R2 Infrequent Access (IA)       | Monthly Free Tier (Standard Only) |
| :------------------------------ | :-------------------------------------------------------------------- | :------------------------------ | :-------------------------------- |
| **Storage**                     | `$0.0185 / GB-month` (was `$0.015`)                                   | `$0.01 / GB-month` (30-day min) | `10 GB-month`                     |
| **Class A Ops (writes/lists)**  | `$4.50 / million`                                                     | `$9.00 / million`               | `1 million`                       |
| **Class B Ops (reads)**         | `$0.36 / million`                                                     | `$0.90 / million`               | `10 million`                      |
| **Data Retrieval (processing)** | `$0.00`                                                               | `$0.01 / GB`                    | None (IA has no free tier)        |
| **Internet Egress**             | Free                                                                  | Free                            | Free                              |
| **Buckets per Account**         | First `100,000` included; `$0.10 / mo` each above (up to `1,000,000`) | Shared across classes           | `100,000` buckets                 |

### Concrete Cost & Break-Even Analysis

- **Billing-unit ceiling rounding**: Cloudflare rounds every billable dimension **up** to the next whole unit (`1,000,001` ops bills as `2 million`; `1.1 GB-month` bills as `2 GB-month`; `1.1 GB` IA retrieval bills as `2 GB`).
- **Standard vs. IA break-even**:
  - Storage savings on IA = `$0.0185 - $0.01 = $0.0085 / GB-month`.
  - Reading `1 GB` once from IA costs `$0.01` in retrieval processing alone (excluding the 2.5x higher Class B op rate and 2x Class A op rate).
  - Ignoring op fees, IA is cheaper than Standard **only when a stored GB is read fewer than `0.85` times per month** (roughly less than once every **36 days**), _and_ lives at least **30 days** (because IA charges a 30-day minimum storage duration even if deleted or overwritten early).
- **1 TB Nix Binary Cache / Build Artifact Example (post-Mar 15, 2027)**:
  - **1,000 GB Standard** (`990 GB` billable after `10 GB` free): `$18.32/mo` storage (up from `$14.85/mo`, `+$3.47/mo`), `$0.00` for `<= 1M` writes and `<= 10M` reads, `$0.00` egress—even if CI runners pull `50 TB/month` of NARs.
  - **1,000 GB Infrequent Access** read once/month: `$10.00` storage + `$10.00` retrieval + `$9.00` (`1,000` writes rounded up to `1M`? No—Cloudflare's own billing example charges `$9.00` for `1,000` writes due to 1M-unit rounding on IA!) + `$0.90` (`1M` reads) = **`$29.90/mo`**—**63% more expensive** than Standard (`$18.32/mo`)!
  - **Takeaway**: Never put an actively read Nix cache, `sccache` bucket, or hot SlateDB SST tier in Infrequent Access. Reserve IA strictly for cold DR archives, Velero/LINSTOR snapshots, or expired compliance logs accessed `< 1x` per 40+ days.

## 3. Architecture, Limits & 2025–2026 Feature Evolution

### 3.1 Core Limits & Consistency (`Dec 15, 2026`)

Verified from [Cloudflare R2 Limits](https://developers.cloudflare.com/r2/platform/limits/):

- **Object & upload limits**: `5 TiB` max object size (`5 GiB` single-part, `4.995 TiB` multipart, `10,000` parts max), `8,192 bytes` object metadata, unlimited objects per bucket.
- **Per-key write concurrency**: **`1` concurrent write per second to the same object key**—a critical constraint for lockfiles, mutable manifests (`nix-cache-info`, Iceberg metadata pointers, or SlateDB manifest CAS). Use immutable content-addressed keys (`nar/<hash>.nar.zst`) or conditional writes / Durable Object coordination for hot pointers.
- **Bandwidth & API throttling**:
  - Default account bandwidth: **`100 Gbps` upload + `100 Gbps` download** (separate caps). In-flight requests are not dropped when throttled, but latency rises and excess concurrent requests receive `429 Too Many Requests`.
  - Public `r2.dev` endpoints are strictly for testing and throttle at hundreds of RPS; production public buckets (like a Nix binary cache) **must** use a custom domain (`100` custom domains per bucket).
  - Cloudflare REST API is limited to `1,200` requests / 5 minutes account-wide; always use the S3-compatible API or Workers R2 bindings for data-plane traffic.

### 3.2 Local Uploads (`Feb 3, 2026` Open Beta)

With `wrangler r2 bucket local-uploads enable <BUCKET_NAME>`, R2 writes incoming object data to storage infrastructure near the uploading client and asynchronously replicates to the bucket's primary region while preserving **strong consistency** for immediate reads.

- **Vendor-reported benchmark**: Cloudflare observed **up to 75% reduction in Time to Last Byte (TTLB)** for cross-region uploads (illustrative p50 dropping from ~`2 s` to ~`500 ms`), with **zero extra fee** beyond standard Class A operations.
- **Caveat**: Still in Open Beta as of Dec 2026; verify behavior with jurisdictional buckets before enabling on regulated data.

### 3.3 R2 Data Catalog (Basin Catalog) & Automated Table Maintenance (`Oct 2025–Sep 2026`)

R2 Data Catalog embeds a managed **Apache Iceberg REST Catalog** inside an R2 bucket (queryable by Basin SQL / R2 SQL, DuckDB, Spark, Snowflake, PyIceberg):

- **Billing (enabled `Aug 3, 2026`)**: `$9.00 / million` catalog metadata ops (`1M` free/mo); automatic compaction `$0.005 / GB` (`10 GB` free/mo) + `$2.00 / million` objects (`1M` free/mo). Standard R2 storage/ops bill separately.
- **Orphan data-file cleanup (`Apr 22, 2026`)**: `wrangler r2 bucket catalog snapshot-expiration enable <bucket> --older-than-days 7 --retain-last 10` now deletes **both** expired Iceberg metadata manifests and unreferenced Parquet data files, eliminating external Spark `remove_orphan_files` cron jobs.
- **Security & governance (`Jul–Sep 2026`)**: Read-only catalog tokens (`Admin Read only` + read-only R2 storage permission, `Jul 13, 2026`) enforce least-privilege credential vending; manual object deletion in Wrangler/dashboard warns of Iceberg corruption (`Jul 7, 2026`, plus `--cf-r2-data-catalog-check` on `r2 buckets jobs create`); and table-level Maintenance tabs (`Sep 16, 2026`) + GraphQL Analytics (`r2CatalogDataOperationsAdaptiveGroups`, `r2CatalogTableMaintenanceAdaptiveGroups`) expose compaction/expiration telemetry.

### 3.4 Jurisdictions, Sippy, Data Access Logs & Containers FUSE

- **`us` jurisdiction (`Aug 17, 2026`)**: Explicit US storage & processing residency via `https://<ACCOUNT_ID>.us.r2.cloudflarestorage.com` or `jurisdiction: "us"` in Wrangler; **immutable after bucket creation**.
- **Sippy multi-cloud migration (`Jul 24, 2026`)**: On-demand lazy copy-on-read now supports **Azure Blob Storage** (SAS/key) and **any S3-compatible provider** (MinIO, Garage, SeaweedFS, Ceph RGW) alongside AWS S3 and GCS. Caveat: objects `> 199 MiB` may require multiple GETs to finish copying, and concurrent cache misses can trigger duplicate origin fetches.
- **Data Access Logs (`Sep 4, 2026` GA; Observability billing `Dec 1, 2026`)**: Logs object ops across S3 API, Workers bindings, API/dashboard, and public domains—but **only status codes `< 400`**, **best-effort async** (may delay or omit events, unsuitable as a strict compliance audit trail), and **non-jurisdictional buckets only**.
- **Containers FUSE & Sandbox Backups (`Nov 2025–Feb 2026`)**: Cloudflare Containers can mount R2 via FUSE (`tigrisfs`, `s3fs`), and Sandbox SDK's `createBackup()` / `restoreBackup()` stores directory snapshots in R2 (currently FUSE-overlay backed, subject to R2 lifecycle TTLs).

## 4. Failure Modes & Operational Gotchas

1. **June 30, 2027 custom-domain API hard cutoff**: Any IaC module or script still calling `/r2/buckets/{bucket}/custom_domains` (or passing `zoneTag` instead of `zoneId` + `enabled`) will break after June 30, 2027.
2. **IA 1M-unit rounding & one-way lifecycle trap**: Putting small-volume writes into IA triggers full-million rounding (`1,000` writes = `$9.00`), and **lifecycle rules cannot transition objects back from IA to Standard** (moving back requires an explicit `storageClassMigration` bucket job or re-upload).
3. **1 write/sec per key contention**: Writing a shared mutable pointer (e.g., Nix `nix-cache-info`, Attic index, or unsharded manifest) faster than 1 req/sec hits R2's per-key concurrency limit.
4. **R2 Data Catalog manual-delete corruption**: Bypassing the Iceberg REST API via raw S3 `DeleteObject` leaves dangling Iceberg manifest pointers; keep Iceberg warehouse buckets strictly isolated from general blob buckets.
5. **Data Access Logs blind spots**: Status `>= 400` errors (including `403`/`404` probes and `429` throttles) are **not** emitted to Data Access Logs; rely on R2 Bucket Metrics (`Errors by Status Code`, shipped `Nov 3, 2026`) and GraphQL Analytics for error/throttle alerting.
6. **Event Notification 5,000 msg/s per-queue cap**: R2 Event Notifications (`100` rules/bucket, no overlapping prefix/suffix rules) inherit Queues' `5,000 msg/s` per-queue limit; shard high-churn prefixes across multiple queues.

## 5. Cross-Platform, Wasm, Android & Cloudflare/Nix Implications

- **Zero-egress edge distribution for Android/Wasm assets & Nix NARs**: Even at `$0.0185 / GB-month` (+`$3.47/TB-month`), R2's `$0` egress makes it overwhelmingly cheaper than AWS S3 (`$0.09/GB` egress) or GCS for high-fanout downloads—such as `id` Android APK/Wasm bundle distribution, ROC Arcade game assets, and multi-runner Nix/Attic binary cache pulls.
- **Homelab / Self-Hosted S3 Crossover (`Garage` / `SeaweedFS`)**: At the new `$0.0185 / GB-month` rate (`~$18.50/TB-month`), multi-terabyte cold/homelab datasets (e.g., `10+ TB` raw media, VM backups, or large `atlas` training corpora) cross over faster toward self-hosted [Garage v2.6 / SeaweedFS 4.59](./seaweedfs-459-vs-garage-26-ceph-rgw-and-cloudflare-r2-for-nix-cache-and-atlas-storage-2026.md) on the Threadripper cluster, while **Sippy** (`Jul 2026` S3-compatible support) enables seamless hybrid burst/migration between homelab S3 and R2 without double egress.

## 6. Concrete Relevance & Action Plan for `developing-today/code`

1. **Cloudflare R2 Nix Binary Cache (before Mar 15, 2027)**:
   - Keep active NARs on **Standard** (`$0.0185/GB-mo`), add an object lifecycle rule to expire unreferenced/old CI build artifacts beyond retention (e.g., 30–60 days) so the `+23.3%` rate increase is offset by tighter GC, and enable **Local Uploads** (`wrangler r2 bucket local-uploads enable`) to cut cross-region CI push TTLB.
   - Serve the cache through a **custom domain** (never `r2.dev`) and audit any OpenTofu/Terraform/script calls to `/custom_domains` before the **June 30, 2027** deprecation deadline.
2. **`atlas` & `fleet` (Iceberg / DuckLake / SlateDB)**:
   - Isolate Iceberg tables into dedicated R2 Data Catalog buckets with `--older-than-days 7 --retain-last 10` automatic snapshot expiration (leveraging Apr 2026 orphan data-file deletion) and **read-only API tokens** for DuckDB/Basin SQL readers.
   - Compare R2 Data Catalog compaction (`$0.005/GB` + `$2/M` objects) vs. [DuckLake 1.1](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md) for small-file-heavy `atlas` ingestion streams; batch writes via Basin Pipelines to avoid the `$2/M` small-object compaction multiplier.
3. **`launchpad` & `id` (Sandboxes & Edge Sync)**:
   - Use R2 Sandbox SDK `createBackup()` / `restoreBackup()` with short lifecycle TTLs for warm agent workspaces, and pair R2 Event Notifications with Queues pull consumers for asynchronous indexing.

## 7. Primary Sources & References

1. [Cloudflare R2 Changelog (`Oct 2025`–`Dec 8, 2026`)](https://developers.cloudflare.com/changelog/product/r2/) — 2027 `$0.0185/GB` pricing update, `100 Gbps` default bandwidth limit, June 30, 2027 custom-domain API sunset, R2 Data Catalog billing/compaction/orphan-cleanup, `us` jurisdiction, Sippy Azure/S3-compatible support, Local Uploads open beta, Data Access Logs GA, Containers FUSE, and Sandbox Backups.
2. [Cloudflare R2 Pricing (`Dec 15, 2026`)](https://developers.cloudflare.com/r2/pricing/) — Standard vs. Infrequent Access rates, 30-day IA minimum, billing-unit ceiling rounding, and worked billing examples.
3. [Cloudflare R2 Limits (`Dec 15, 2026`)](https://developers.cloudflare.com/r2/platform/limits/) — `5 TiB` object limit, `1` concurrent write/sec per key, `100 Gbps` upload/download default, `100,000` included buckets, `r2.dev` & REST API rate limits.
4. [Cloudflare R2 Storage Classes (`Dec 8, 2026`)](https://developers.cloudflare.com/r2/buckets/storage-classes/) — IA minimum duration and one-way lifecycle transition constraint.
5. [Cloudflare R2 Sippy (`Dec 8, 2026`)](https://developers.cloudflare.com/r2/data-migration/sippy/) — Lazy migration from S3, GCS, Azure Blob, and S3-compatible providers; `199 MiB` multi-GET caveat.
6. [Cloudflare R2 Event Notifications (`Dec 21, 2026`)](https://developers.cloudflare.com/r2/buckets/event-notifications/) — `100` rules/bucket, non-overlapping prefix/suffix rule constraints, `5,000 msg/s` per-queue throughput cap.
7. [Cloudflare R2 Data Access Logs (`Dec 6, 2026`)](https://developers.cloudflare.com/r2/buckets/data-access-logs/) — Workers Observability integration and Dec 1, 2026 Observability billing.
8. [Cloudflare R2 CLI Reference (`Dec 8, 2026`)](https://developers.cloudflare.com/r2/reference/cli-commands/) — `cf r2 buckets create` jurisdictions/storage classes and `r2 buckets jobs create` (`prefixDelete`, `storageClassMigration`, `--cf-r2-data-catalog-check`).
