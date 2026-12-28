---
slug: gcp-memorystore-for-valkey-91-and-cloud-sql-enterprise-plus-pg18-2025-2026-data-cache-hyperdisk-ha-economics-vs-alloydb-and-cnpg-talos-2026
title: "GCP Memorystore for Valkey (9.1) & Cloud SQL for PostgreSQL Enterprise Plus (PG 18): Data Cache, Hyperdisk, HA Economics vs. AlloyDB & Self-Hosted Valkey/CNPG on Talos (2026)"
lane: research-library-lane4
category: databases-authz-infra
status: completed
last_researched_at: 2026-12-28T00:02:00Z
next_refresh_at: 2027-03-28T00:02:00Z
related_issues:
  - "#20785"
related_items:
  - gcp-alloydb-for-postgresql-and-alloydb-express-2025-2026-pg19-preview-z4d-scann-memory-estimator-omni-operator-190-and-vs-cloud-sql-and-cloudnativepg-for-fleet-and-launchpad-2026
  - cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026
  - cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab
  - valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026
  - dragonflydb-v21-dsal-vs-valkey-922-bsd-forkless-for-id-fleet-and-homelab-2026
  - gcp-cloud-run-2025-2026-worker-pools-ga-blackwell-rtx-pro-6000-gpus-instances-direct-vpc-and-vs-cloudflare-containers-and-talos-k8s-for-fleet-and-launchpad-2026
tags:
  - gcp
  - memorystore
  - valkey
  - cloud-sql
  - postgresql
  - alloydb
  - cloudnativepg
  - talos
  - linstor
---

# GCP Memorystore for Valkey (`9.1`) & Cloud SQL for PostgreSQL Enterprise Plus (`PG 18`): Data Cache, Hyperdisk, HA Economics vs. AlloyDB & Self-Hosted Valkey/CNPG on Talos (2026)

## Executive Summary

Across 2025–2026, Google Cloud repositioned its core managed cache and relational SQL offerings around two clear defaults: **[Memorystore for Valkey](https://docs.cloud.google.com/memorystore/docs/valkey/release-notes)** (reaching **Valkey `9.1`** in July 2026 with GA ACL policies, Vector Search, multi-VPC Private Service Connect, cross-region replication, and smaller `custom-pico`/`custom-micro` node shapes) and **[Cloud SQL for PostgreSQL Enterprise Plus](https://cloud.google.com/sql/pricing)** (supporting **PostgreSQL 18** + `PostGIS 3.6.0`, <1 s planned maintenance under a **99.99% SLA**, local NVMe **Data Cache**, and **Hyperdisk Balanced** on C4/N4 machines).

For `developing-today/code`, understanding the **exact economic cliff** is critical: Cloud SQL Enterprise Plus carries a **~30% per-vCPU/GiB premium** over Enterprise, **doubles all CPU/RAM/storage costs for HA** (with a non-readable standby), and eliminates `1:4` vCPU:RAM shapes (forcing 8 vCPU / 32 GB workloads onto 8 vCPU / 64 GB, ~\$1,768/month on N2 with Data Cache). For workloads backed by Google Cloud credits (Cloud Run + PSC), Memorystore for Valkey `9.1` and Cloud SQL Enterprise (or AlloyDB Express) offer low-ops managed reliability; for our long-term `Fleet`/`Super`/homelab core, **self-hosted [Valkey `9.2`](./valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026.md) and [CloudNativePG `1.30`](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md) on Talos + LINSTOR** retain full `superuser` control, custom extensions, readable replicas, and zero cloud HA multiplier.

## GCP Memorystore for Valkey (`2025`–`2026` Evolution)

### Key Milestones ([Official Release Notes](https://docs.cloud.google.com/memorystore/docs/valkey/release-notes))

- **Engine Currency**: Added **Valkey `9.0`** (Jan 23, 2026, Preview) and **Valkey `9.1`** (July 27, 2026), keeping managed Valkey closely aligned with upstream BSD-licensed Valkey rather than legacy Redis.
- **Security & Networking**:
  - **ACL Policies GA** (Aug 31, 2026): Fine-grained user/service rules scoping key prefixes, commands, operations, and Pub/Sub channels.
  - **Shared & Customer-Managed CA GA** (Apr 16, 2026) + **Multi-VPC Private Service Connect (PSC)** and **Cross-Region Replication GA** (Apr 2, 2025).
  - **Security Patching ([Maintenance Changelog](https://docs.cloud.google.com/memorystore/docs/valkey/maintenance-changelog), Dec 3, 2026)**: Managed patching covered `CVE-2026-8376`, `CVE-2026-7017`, and `CVE-2025-15649` (`MEMORYSTORE_20260924_00_00`).
- **Topology & Sizing Flexibility**:
  - **Cluster Mode Disabled** (Apr 16, 2025, Preview) alongside Cluster Mode Enabled for simpler drop-in single-shard apps.
  - **Up to 5 replicas per primary GA** (Oct 6, 2025) and zone-outage resilient instance creation GA (Oct 17, 2025).
  - **Right-Sized Node Shapes (Oct 2026 `gcloud` CLI)**: Added `custom-pico`, `custom-micro`, `custom-mini`, `highcpu-medium`, `standard-large`, and `highmem-2xlarge`—lowering the minimum entry cost for small caches and dev/staging environments.
- **Vector Search & Operations**: Vector Search GA (Apr 22, 2025), Simulate Maintenance Event GA (Mar 17, 2026), Self-Managed Redis/Valkey Migration Preview (Apr 16, 2026), Node-Level Cloud Monitoring Metrics Preview (June 4, 2026), and Remote MCP Server Preview (Apr 6, 2026).

## Cloud SQL for PostgreSQL Enterprise Plus (`2025`–`2026` Architecture & Economics)

### Pricing & Unit Economics (`us-central1`, N2, [Official Cloud SQL Pricing](https://cloud.google.com/sql/pricing))

| Resource (N2, `us-central1`)  | Enterprise (Zonal)                              | Enterprise (HA)            | Enterprise Plus (Zonal)                      | Enterprise Plus (HA)           |
| :---------------------------- | :---------------------------------------------- | :------------------------- | :------------------------------------------- | :----------------------------- |
| **vCPU (per hour)**           | \$0.0413                                        | \$0.0826                   | \$0.0537 (~+30%)                             | \$0.1074                       |
| **Memory (per GiB-hour)**     | \$0.0070                                        | \$0.0140                   | \$0.0091 (~+30%)                             | \$0.0182                       |
| **Data Cache (per GiB-hour)** | N/A                                             | N/A                        | \$0.000219178                                | \$0.000438356                  |
| **SLA & Planned Maintenance** | 99.95% (excludes maint; 5–10 min, `<`30 s drop) | 99.95% (~60 s HA failover) | **99.99%** (includes maint; **`<`1 s** drop) | **99.99%** (~60 s HA failover) |

- **Committed Use Discounts (CUDs)**: 25% off (1-year) or 52% off (3-year) on vCPU and memory only—excluding storage, network egress, and extended support fees.
- **Hidden Multiplier #1 — Non-Readable HA Standby**: Enabling HA doubles vCPU, memory, and storage costs, yet the standby does **not** serve read queries; read scaling requires provisioning separate full-price read replicas ([ClickHouse Nov 24, 2026 Analysis](https://clickhouse.com/resources/engineering/cloud-sql-postgres-alternatives)).
- **Hidden Multiplier #2 — No `1:4` Shapes on Enterprise Plus**: Enterprise Plus drops `1:4` vCPU:RAM ratios, forcing an 8 vCPU / 32 GB Enterprise instance onto 8 vCPU / 64 GB (estimated ~\$523/month for 2/16 and ~\$1,768/month for 8/64 N2 with Data Cache enabled).

### Storage, IOPS, Data Cache & Extension Boundaries

1. **Standard SSD vs. Hyperdisk Balanced**:
   - Standard SSD IOPS/throughput are fixed by vCPU count and disk size (2–7 vCPU caps at 15,000 IOPS / 240 MiB/s zonal, and **HA cuts write throughput roughly in half to ~120 MiB/s**).
   - **Hyperdisk Balanced** (C4, C4A, C4D, N4 series) decouples performance: 1–4 TB disks default to 16,000 IOPS and 750 MiB/s, configurable up to 500 IOPS/GB (160,000 max / 100,000 HA; ~\$0.02/IOPS-month above 3,000 baseline, tunable once every 4 hours).
   - **Storage Shrink Caveat**: Online disk shrinking was only added **April 6, 2026** and Google warns it "may cause downtime"; storage is billed on provisioned capacity, not used bytes.
2. **Data Cache Volatility**: Enterprise Plus's local NVMe Data Cache accelerates **reads only** and is **wiped on maintenance events and machine-type changes**, causing cold-cache latency spikes after resizes.
3. **No `superuser` & Allow-Listed Extensions**: Customers receive `cloudsqlsuperuser` (not true `superuser`, so `pg_dumpall --globals` fails during role migrations). Allow-listed extensions include `pgvector 0.8.5`, `PostGIS` (`3.6.0` on **PostgreSQL 18**, `3.5.2` on 13–17), `pg_cron`, `pglogical`, `pg_partman`, `pg_repack`, and `pg_hint_plan`, while **custom C/Rust extensions are blocked**.

## Architecture Comparison: GCP Managed vs. Self-Hosted Talos + LINSTOR

| Dimension                 | Cloud SQL Enterprise Plus (`PG 18`)                         | GCP AlloyDB (`PG 19` preview)               | CloudNativePG `1.30` (Talos + LINSTOR)               | Memorystore for Valkey `9.1` vs. Self-Hosted Valkey `9.2`                          |
| :------------------------ | :---------------------------------------------------------- | :------------------------------------------ | :--------------------------------------------------- | :--------------------------------------------------------------------------------- |
| **Control & Extensions**  | `cloudsqlsuperuser` only; fixed allow-list                  | Managed; columnar engine + ScaNN            | **Full `superuser`**, custom ImageVolume extensions  | Managed ACLs/PSC/Vector vs. full Valkey `9.2` forkless BGSAVE                      |
| **HA & Read Scaling**     | 2× bill; standby **unreadable**; ~60 s failover             | Shared disaggregated storage; readable pool | Readable standbys; fast lease failover (`CNPG 1.30`) | Up to 5 replicas/primary + cross-region vs. self-managed Sentinel/Cluster          |
| **Storage / IOPS Model**  | Provisioned SSD or Hyperdisk Balanced; read-only Data Cache | Distributed log-structured storage          | Local NVMe / DRBD-LINSTOR (zero cloud IOPS tax)      | Managed RAM nodes (`custom-pico`+) vs. bare-metal RAM                              |
| **Best Fit in Our Stack** | Short-term GCP-credit apps needing `<`1 s maint SLA         | High-throughput HTAP/vector on GCP          | **`Fleet` / `Super` / homelab primary Postgres**     | Memorystore `custom-pico`/`micro` for Cloud Run; self-hosted Valkey `9.2` on Talos |

## Concrete Relevance to `developing-today/code`

1. **GCP Credits Strategy (`Cloud Run` + `Memorystore` + `Cloud SQL`)**: When deploying bursty or credit-funded GCP services via **[Cloud Run](./gcp-cloud-run-2025-2026-worker-pools-ga-blackwell-rtx-pro-6000-gpus-instances-direct-vpc-and-vs-cloudflare-containers-and-talos-k8s-for-fleet-and-launchpad-2026.md)**, pair `Direct VPC` / PSC with **Memorystore for Valkey `9.1`** (`custom-pico`/`custom-micro` with GA ACLs) and **Cloud SQL Enterprise** (skipping Enterprise Plus unless `<`1 s planned maintenance SLA or Hyperdisk IOPS strictly justifies the ~30% + 1:8 RAM shape tax).
2. **Primary `Fleet` / `Super` / Homelab Postgres**: Stay on **[CloudNativePG `1.30`](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md) + `pgvector` on Talos + LINSTOR**—avoiding Cloud SQL's 2× non-readable HA standby penalty, `superuser` restrictions, and provisioned-storage lock-in.
3. **Cache & Streams (`id` / `Fleet`)**: Use self-hosted **[Valkey `9.2`](./valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026.md)** on Talos/homelab (capturing forkless BGSAVE and zero node-hour billing) while keeping Memorystore for Valkey `9.1` as the drop-in GCP managed twin with identical client protocol compatibility.

## Verified Facts vs. Third-Party Estimates vs. Open Gaps

- **Verified Facts**: Memorystore for Valkey release dates (`9.0` Jan 23, 2026; `9.1` July 27, 2026; ACLs GA Aug 31, 2026; Vector Search GA Apr 22, 2025; Cross-Region Replication & Multi-VPC PSC Apr 2, 2025; 5 replicas/primary Oct 6, 2025; `custom-pico`/`custom-micro` Oct 2026 CLI; patched `CVE-2026-8376`/`CVE-2026-7017`/`CVE-2025-15649`); Cloud SQL N2 `us-central1` hourly rates (Enterprise \$0.0413/vCPU-hr, Enterprise Plus \$0.0537/vCPU-hr, 2× HA multiplier, 25%/52% CUDs, Data Cache \$0.000219178/GiB-hr), 99.95% vs. 99.99% SLA, ~60 s HA failover, April 6, 2026 storage shrink, Hyperdisk Balanced IOPS tiers, and `cloudsqlsuperuser` / `PostGIS 3.6.0` on PostgreSQL 18.
- **Third-Party Estimates**: ClickHouse's monthly N2 Enterprise Plus totals (~\$523 for 2/16, ~\$1,768 for 8/64 with Data Cache) are modeled regional examples rather than universal invoices.
- **Open Gaps (Next Refresh: Q1 2027)**:
  - General Availability date for Memorystore for Valkey Cluster Mode Disabled, Self-Managed Migration, and Remote MCP Server, plus exact `custom-pico`/`custom-micro` hourly pricing.
  - Whether Cloud SQL Enterprise Plus introduces `1:4` vCPU:RAM shapes or readable HA standbys in 2027.

## Related Research in This Catalog

- [GCP AlloyDB for PostgreSQL & AlloyDB Express (`2025`–`2026`): PG 19 Preview, `z4d` ScaNN & Omni Operator `1.9.0` vs. Cloud SQL & CNPG](./gcp-alloydb-for-postgresql-and-alloydb-express-2025-2026-pg19-preview-z4d-scann-memory-estimator-omni-operator-190-and-vs-cloud-sql-and-cloudnativepg-for-fleet-and-launchpad-2026.md)
- [CloudNativePG `1.28`–`1.30` (`2025`–`2026`): Lease Failover, Image Catalog Extensions, `DatabaseRole` CRD & `CVE-2026-44477`](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
- [CloudNativePG `1.30` with `pgvector` and LINSTOR on Talos Homelab](./cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md)
- [Valkey `8.1`–`9.2.2` (`2025`–`2026`): Forkless BGSAVE, Compressed Replication, B-Tree ZSETs, ACL Roles & Sentinel CVEs](./valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026.md)
- [DragonflyDB `v2.1` DSAL vs. Valkey `9.2.2` BSD Forkless for `id`, `Fleet` & Homelab](./dragonflydb-v21-dsal-vs-valkey-922-bsd-forkless-for-id-fleet-and-homelab-2026.md)
- [GCP Cloud Run (`2025`–`2026`): Worker Pools GA, Blackwell RTX PRO 6000 GPUs, Direct VPC vs. Cloudflare Containers & Talos K8s](./gcp-cloud-run-2025-2026-worker-pools-ga-blackwell-rtx-pro-6000-gpus-instances-direct-vpc-and-vs-cloudflare-containers-and-talos-k8s-for-fleet-and-launchpad-2026.md)

## Primary Sources & Citations

1. [Google Cloud Docs: Memorystore for Valkey Release Notes (`2025`–`2026`)](https://docs.cloud.google.com/memorystore/docs/valkey/release-notes)
2. [Google Cloud Docs: Memorystore for Valkey Maintenance Changelogs (`CVE-2026-8376`, `CVE-2026-7017`)](https://docs.cloud.google.com/memorystore/docs/valkey/maintenance-changelog)
3. [Google Cloud CLI Release Notes (`custom-pico`, `custom-micro`, `custom-mini` Valkey Nodes, Oct 20, 2026)](https://docs.cloud.google.com/sdk/docs/release-notes)
4. [Google Cloud Pricing: Cloud SQL for PostgreSQL (Enterprise & Enterprise Plus, CUDs, Data Cache)](https://cloud.google.com/sql/pricing)
5. [ClickHouse Engineering: Alternatives to Cloud SQL for PostgreSQL in 2026 (Nov 24, 2026)](https://clickhouse.com/resources/engineering/cloud-sql-postgres-alternatives)
