# GCP AlloyDB for PostgreSQL & AlloyDB Express (2025–2026): PG 19 Preview, Z4D, Optimized AI Functions GA, ScaNN Memory Estimator, Omni Operator 1.9.0 & Cloud SQL / CloudNativePG Economics for `fleet` and `launchpad`

- **Category:** Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Status:** Living Research Entry (verified December 2026)
- **Tracking:** `Refs #20785`
- **Target Systems:** `launchpad` (managed PostgreSQL / vector / dev-sandbox tiers on GCP), `fleet` (self-hosted CloudNativePG on Talos vs. managed GCP & AlloyDB Omni TCO)

## 1. Executive Summary

By December 2026, Google Cloud's PostgreSQL portfolio split cleanly into four operational tiers—**Cloud SQL Enterprise**, **Cloud SQL Enterprise Plus**, **AlloyDB for PostgreSQL (Managed)**, and **AlloyDB Express (Scale-to-Zero Preview, billing live Dec 2026)**—alongside **AlloyDB Omni (Operator 1.9.0 / DB 18.4.0)** for self-hosted clusters:

1. **Late-2026 AlloyDB for PostgreSQL Milestones (Dec 2026):**
   - **PostgreSQL 19 compatibility in Preview (Dec 16, 2026)** via `gcloud beta alloydb` / `v1beta` ([AlloyDB Release Notes](https://docs.cloud.google.com/alloydb/docs/release-notes)).
   - **Z4D machine series GA** in `us-central1`, `us-east4`, and `us-east5`, alongside per-node scaling up to **288 vCPUs / 2,232 GiB RAM** and up to **20 read pool nodes** per cluster (plus up to **5 secondary clusters** for cross-region DR with zero-data-loss planned switchover) ([AlloyDB Release Notes](https://docs.cloud.google.com/alloydb/docs/release-notes), [Bytebase Pricing Analysis](https://www.bytebase.com/blog/understanding-google-alloydb-pricing/)).
   - **Optimized AI Functions GA (Dec 21, 2026):** Online blocking proxy-model training enabled by default (`proxy_models_training_wait_timeout = 60s`) with `auto`, `random`, `stratified`, and `uncertainty` sampling strategies ([AlloyDB Release Notes](https://docs.cloud.google.com/alloydb/docs/release-notes)).
   - **ScaNN Index OOM Guard (`google_vector.estimate_scann_min_build_mem()`, Dec 10, 2026):** Returns suggested minimum `maintenance_work_mem` in kB before building large ScaNN vector indexes, mitigating production OOM crashes ([AlloyDB vs. Cloud SQL Guide](https://moderniser.repo.cont-aid.com/en/alloydb-vs-cloud-sql-postgresql-vs-alloydb-express-guide.html)).
2. **AlloyDB Express (Scale-to-Zero Preview, Billing Started Dec 2026):** Targets dev/test and ephemeral AI coding-agent sandboxes at **`$0.115 / CU-hour` + `$0.30 / GB`** (`us-west1` rates; `1 CU = 1 vCPU + 4 GB`, max `2 CU` and `20 GB` hard write cap, **no HA**, scales compute to `$0` after 15 minutes idle with ~20s wake-up) ([ClickHouse Cloud SQL Alternatives](https://clickhouse.com/resources/engineering/cloud-sql-postgres-alternatives), [AlloyDB vs. Cloud SQL Guide](https://moderniser.repo.cont-aid.com/en/alloydb-vs-cloud-sql-postgresql-vs-alloydb-express-guide.html)).
3. **AlloyDB Omni Operator 1.9.0 & Support Policy (Oct 13, 2026):** Operator **1.9.0** (supported through Oct 13, 2027) pairs with **AlloyDB Omni 18.4.0 / 17.10.0 / 16.14.0 / 15.18.0**; production Omni requires a **`$40 / vCPU-month`** commercial subscription across all vCPUs (free only for PoC/eval/non-commercial dev), making **CloudNativePG on Talos + LINSTOR** strictly cheaper for self-hosted `fleet` clusters unless AlloyDB's columnar engine or ScaNN index halves compute ([AlloyDB Omni Version Policies](https://docs.cloud.google.com/alloydb/omni/docs/db-version-policies), [AlloyDB Omni Additions](https://docs.cloud.google.com/alloydb/omni/docs/additions-to-postgresql), [ClickHouse Analysis](https://clickhouse.com/resources/engineering/cloud-sql-postgres-alternatives)).

## 2. Architecture & Disaggregated Storage Economics

Unlike Cloud SQL (which attaches per-instance SSD/Hyperdisk volumes and bills storage **2x for HA** plus **1x per read replica**), **AlloyDB for PostgreSQL** separates stateless PostgreSQL compute nodes from a **shared regional distributed storage layer** ([Bytebase 2026 Pricing](https://www.bytebase.com/blog/understanding-google-alloydb-pricing/), [AlloyDB vs. Cloud SQL Guide](https://moderniser.repo.cont-aid.com/en/alloydb-vs-cloud-sql-postgresql-vs-alloydb-express-guide.html)):

- **1x storage billing across HA & read pools:** Data storage is billed once (`$0.338939 / GB-month` in `us-east1`) on actual used capacity—even with HA primary/standby and up to 20 read pool nodes—versus Cloud SQL SSD (`$0.17 / GB-month` multiplied by 2x for HA and again for every read replica).
- **Transaction log storage:** First 7 days free, then `$0.113004 / GB-month` (`us-east1`), matching backup storage (`$0.113004 / GB-month` vs. Cloud SQL `$0.08 / GB-month`).
- **Compute premium vs. HTAP/ScaNN speedup:** Headline compute rates in `us-east1` are **`$54.51 / vCPU-month`** and **`$9.24 / GB-RAM-month`** (~39% above Cloud SQL Enterprise Plus's `$39.20 / vCPU` and `$6.64 / GB`). Both share identical Committed Use Discounts (**25% for 1-year**, **52% for 3-year**).
- **Vendor claims vs. verified crossover:** Google claims >2x faster OLTP (up to 4x with atomic I/O on Omni), up to 100x faster analytical queries via the in-memory columnar engine, and up to 6x–10x faster ScaNN vector search vs. standard `pgvector` HNSW ([AlloyDB Omni Overview](https://cloud.google.com/alloydb/omni)). For pure CRUD/OLTP at equal vCPUs, AlloyDB costs ~13%–39% more than Cloud SQL Enterprise Plus; AlloyDB wins economically **only when** (a) columnar/ScaNN acceleration lets you halve compute size, or (b) multi-TiB databases with multiple read replicas make Cloud SQL's 3x–4x multiplied SSD billing exceed AlloyDB's 1x shared storage.

## 3. 2026 Pricing & Architecture Comparison Matrix

| Dimension                          | Cloud SQL Enterprise        | Cloud SQL Enterprise Plus             | AlloyDB for PostgreSQL                       | AlloyDB Express (Preview)                      | CloudNativePG 1.30 (Self-Hosted Talos)           |
| :--------------------------------- | :-------------------------- | :------------------------------------ | :------------------------------------------- | :--------------------------------------------- | :----------------------------------------------- |
| **SLA / Availability**             | 99.95% (~60s failover)      | 99.99% (<10s maintenance)             | 99.99% (HA + 5 secondary clusters)           | None (zonal, no HA)                            | Operator-managed HA (DRBD/LINSTOR)               |
| **Max Node Scale**                 | 96 vCPU / 624 GiB           | 128 vCPU / 864 GiB                    | **288 vCPU / 2,232 GiB** + 20 read nodes     | **1–2 CU** (2 vCPU / 8 GB max)                 | Hardware-bound                                   |
| **Storage Billing**                | Per-instance SSD (2x HA)    | Per-instance SSD (2x HA) + Data Cache | **1x shared regional storage** (`$0.339/GB`) | `$0.30/GB` (20 GB hard cap)                    | Raw NVMe / LINSTOR hardware cost                 |
| **Compute (us-east1 / Medium HA)** | ~$315 (2c16G) / ~$979 (Med) | ~$521 (2c16G) / ~$1,768 (Med)         | ~$546 (2c16G) / ~$1,445 (Med; ~$772 3Y CUD)  | `$0.115/CU-hr` (scales to `$0` after 15m idle) | Infra only (~$0 license; vs. Omni `$40/vCPU-mo`) |
| **Vector & HTAP**                  | `pgvector` (HNSW/IVFFlat)   | `pgvector` + Data Cache               | `pgvector` + **ScaNN** + **Columnar Engine** | `pgvector` + **ScaNN** + AlloyDB AI            | `pgvector` + any PG extension / superuser        |
| **Superuser & Portability**        | No superuser; GCP only      | No superuser; GCP only                | No superuser; GCP (or paid Omni)             | No superuser; GCP only                         | **Full superuser**, any extension, 100% portable |

## 4. Failure Modes & Operational Caveats

1. **AlloyDB Express production misuse:** Billing started in December 2026, and Express has **no HA**, a **20 GB hard write cap**, max **2 vCPUs**, and a **~20-second cold wake-up** after 15 minutes idle—strictly for dev/test and ephemeral coding-agent sandboxes, not production `launchpad` traffic.
2. **ScaNN index build OOMs:** Building large ScaNN vector indexes without sizing `maintenance_work_mem` causes OOM kills; always call `google_vector.estimate_scann_min_build_mem()` (added Dec 10, 2026) in migrations before `CREATE INDEX`.
3. **Optimized AI Functions blocking timeout (Dec 21, 2026):** Because online proxy-model training is enabled by default and blocks initial queries for up to `60s`, latency-sensitive OLTP paths must explicitly disable or pre-warm proxy models.
4. **AlloyDB Omni commercial licensing boundary:** Omni is **proprietary commercial software** (`$40 / vCPU-month` in production across all vCPUs, with standby licensing terms not publicly specified); free use is strictly limited to evaluation, PoCs, and non-commercial development ([AlloyDB Omni Additions](https://docs.cloud.google.com/alloydb/omni/docs/additions-to-postgresql), [ClickHouse Analysis](https://clickhouse.com/resources/engineering/cloud-sql-postgres-alternatives)).
5. **Cloud SQL Extended Support cliff:** Running EOL PostgreSQL major versions on Cloud SQL triggers `$0.07/vCPU-hr` (years 1–2) and `$0.14/vCPU-hr` (year 3, doubled for HA, excluded from CUDs)—making major-version upgrades mandatory on managed GCP.

## 5. Concrete Relevance to `fleet` and `launchpad`

- **`launchpad` (GCP-Hosted / Credits):**
  - Use **AlloyDB Express** for ephemeral PR/dev/agent databases where scale-to-zero after 15m idle saves >80% vs. always-on Cloud SQL.
  - Default production CRUD/OLTP on GCP to **Cloud SQL Enterprise / Enterprise Plus** (or Turso/D1 for edge workloads); escalate to **AlloyDB for PostgreSQL** only when **ScaNN vector search**, **in-memory columnar HTAP**, or **multi-TiB read-pool storage consolidation** offsets its ~39% compute premium.
- **`fleet` (Self-Hosted Talos / Homelab):**
  - Keep **CloudNativePG 1.30 + `pgvector` + LINSTOR** as the standard self-hosted PostgreSQL stack on Talos—avoiding AlloyDB Omni's `$40 / vCPU-month` commercial license and retaining full PostgreSQL superuser & extension freedom. Track AlloyDB Omni **Operator 1.9.0** (PostgreSQL 18.4.0) only as a reference for enterprise customer deployments that already hold Google Cloud Omni entitlements.

## 6. Related Catalog Entries

- [GCP AlloyDB Omni 18.4 & Operator 1.8.2 vs. Turso and CockroachDB (2026)](./gcp-alloydb-omni-184-operator-182-vs-turso-and-cockroachdb-2026.md)
- [CloudNativePG 1.28 to 1.30 (2025–2026): Lease Failover, Image Catalog Extensions, DatabaseRole CRD & CVE-2026-44477](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
- [CockroachDB 26.2 LTS, 26.4 GA & Spanner Omni (2026 Refresh)](./cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md)
- [CockroachDB & Pebble (Sep 2026): Closed-Source Repo Transition, v26.2.15 LTS, v26.4.3 & Exit Path Audit](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md)
- [ElectricSQL v1.0 to v1.5 (2025–2026): Postgres Shapes, Chunked Log SQLi Fix & Databricks Cloud Shutdown](./electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md)
- [Cozystack 1.7 to 1.8: Blockstor-Go, LINSTOR, Talm, Talos 1.14, DRBD/ZFS Gotchas & CNCF Incubation](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)

## 7. Primary Sources

- [Google Cloud: AlloyDB for PostgreSQL Release Notes (Dec 2026 — PG 19 Preview, Z4D GA, Optimized AI Functions GA)](https://docs.cloud.google.com/alloydb/docs/release-notes)
- [Google Cloud: AlloyDB Omni Database & Kubernetes Operator 1.9.0 Version Policies](https://docs.cloud.google.com/alloydb/omni/docs/db-version-policies)
- [Google Cloud: AlloyDB Omni Additions to Standard PostgreSQL & Commercial Licensing](https://docs.cloud.google.com/alloydb/omni/docs/additions-to-postgresql)
- [Google Cloud: AlloyDB Omni Product Overview](https://cloud.google.com/alloydb/omni)
- [Bytebase: Understanding Google Cloud AlloyDB Pricing (Updated Jul 22, 2026)](https://www.bytebase.com/blog/understanding-google-alloydb-pricing/)
- [ClickHouse Engineering: Alternatives to Cloud SQL for PostgreSQL in 2026 (Nov 24, 2026)](https://clickhouse.com/resources/engineering/cloud-sql-postgres-alternatives)
- [AlloyDB vs. Cloud SQL vs. AlloyDB Express Break-Even & ScaNN Design Guide (Dec 13, 2026)](https://moderniser.repo.cont-aid.com/en/alloydb-vs-cloud-sql-postgresql-vs-alloydb-express-guide.html)
