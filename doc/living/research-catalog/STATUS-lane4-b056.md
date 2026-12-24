# Research Library Status — Lane 4 (`databases-authz-infra`) — Batch `b056`

- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b056`
- **Published At**: `2026-12-24T09:14:00Z`
- **Base Commit**: `6501830b0a31f9ae8b13a00012562df882eef2a9`
- **Bundle**: `research-library-lane4-b056-v1`
- **Tracking**: `Refs #20785`

## Completed & Refreshed Items (`b056`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `ducklake-10-sql-catalog-vs-apache-iceberg-v3-2026` | Open Table Formats & Analytical Storage | `databases-authz-infra` | `r2` (new) | `2026-12-24` | `2027-06-24` | `ducklake-vs-r2-iceberg-for-launchpad-and-fleet-starter`, `cloudflare-durable-objects-sqlite-and-r2-iceberg-2026`, `turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **DuckLake `1.0`** (Apr 13, 2026, DuckDB `1.5.2`) → **`1.1`** stores table metadata in an ACID SQL DB (Postgres/SQLite/DuckDB/Quack) with open Parquet files, default 10-row **Data Inlining**, Sorted Tables, nested `GEOMETRY`, and multi-table ACID; **Iceberg v3** (deletion vectors, REST Catalog) remains the universal multi-engine standard. | Benchmark DuckLake `1.1` (Postgres + R2) vs. R2 Data Catalog Iceberg on small-commit telemetry workloads. |
| `xen-orchestra-6-to-610-rbac-vmk-live-mount-and-vates-hardening-2026` | Hypervisors, Virtualization & Security Hardening | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `xo6-deny-by-default-rbac-and-xcp-ng-83-hardening-starter`, `xcp-ng-83-lts-and-xostor-2025-2026-refresh-...`, `comfy-stack-disambiguation-comfyui-k8s-vs-cozystack-2026` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **XO `6.1`–`6.10`** (Jan–Oct 2026) adds Kubernetes CCM, backup **live mount** (`6.9`), **3x faster full mirrors** + live restore preview + KubeCon **VMK** preview (`6.10`); **Vates Hardening Guide v0.4** (Nov 2026) establishes deny-by-default RBAC for XO 6 & REST API, Secure Boot/vTPM, and immutable backups. | Track VMK maturation vs. Talos 1.15 Hypervisor / KubeVirt for homelab VM workloads. |
| `comfy-stack-disambiguation-comfyui-k8s-vs-cozystack-2026` | Kubernetes Platforms, Bare-Metal Private Cloud & GPU Workloads | `databases-authz-infra` | `r2` (new) | `2026-12-24` | `2027-06-24` | `cozystack-v18-cve-audit-and-comfyui-k8s-helm-starter`, `starter-cozystack-v160-talos-kubevirt-linstor-bare-metal-private-cloud-evaluation-2026`, `talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | Disambiguates "Comfy stack" into **Cozystack (`v1.6`–`v1.8`, Talos + KubeVirt + LINSTOR/DRBD + Cilium)**—noting the critical Dec 22, 2026 **Keycloak `CVE-2026-127227` (CVSS 9.6)** patch (`26.8.4-0`) and `SecurityGroup` non-default-deny caveat—and **ComfyUI (`Comfy-Org/ComfyUI`)** Kubernetes Helm / serverless GPU stacks. | Validate Cozystack `v1.8` upgrade path and LINSTOR 15s liveness probe on Threadripper homelab. |

## Starter Drafts Added (`b056`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `ducklake-vs-r2-iceberg-for-launchpad-and-fleet-starter` | Open Table Formats & Analytical Storage | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `ducklake-10-sql-catalog-vs-apache-iceberg-v3-2026` |
| `xo6-deny-by-default-rbac-and-xcp-ng-83-hardening-starter` | Hypervisors, Virtualization & Security Hardening | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `xen-orchestra-6-to-610-rbac-vmk-live-mount-and-vates-hardening-2026` |
| `cozystack-v18-cve-audit-and-comfyui-k8s-helm-starter` | Kubernetes Platforms, Bare-Metal Private Cloud & GPU Workloads | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `comfy-stack-disambiguation-comfyui-k8s-vs-cozystack-2026` |

## Newly Queued Items for Lane 4 (`lane4-b057+`)

1. **`minio-deprecation-and-s3-compatible-object-storage-alternatives-2026`** (`queued`, priority: high) — Evaluate self-hosted S3-compatible alternatives (Garage, RustFS, SeaweedFS, Ceph RGW) following late-2026 MinIO deprecation concerns for homelab/Fleet backups and DuckLake/Iceberg storage.
2. **`talos-omni-115-fips-etcd-ca-rotation-and-agent-substrate-2026`** (`queued`, priority: high) — Deep-dive Sidero Omni `1.14`–`1.15` (Dec 17, 2026: VM/container pages, beta config contract upgrades, rolling etcd CA rotation, FIPS 140-3 builds, Agent Substrate on bare metal).
3. **`google-spanner-graph-and-cockroachdb-2026-multi-shard-refresh`** (`queued`, priority: medium) — Refresh Google Spanner Graph (ISO GQL) and CockroachDB late-2026 multi-region/multi-shard advances for `atlas` and `fleet`.
4. **`apache-paimon-10-streaming-lakehouse-vs-hudi-10-and-iceberg-v4-2026`** (`queued`, priority: medium) — Track Apache Paimon `1.0` LSM streaming lakehouse semantics vs. Hudi `1.0` and emerging Iceberg v4 commit economics.
