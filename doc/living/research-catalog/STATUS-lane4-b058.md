# Research Library Status Tracker — Lane 4 Batch `b058`

- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b058`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Completed & Refreshed in `lane4-b058`

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026` | Software-Defined Block Storage, DRBD & Kubernetes CSI | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `linstor-consistency-groups-and-evacuation-guardrails-for-talos-starter`, `drbd-92-linstor-and-piraeus-operator-2026-refresh`, `piraeus-211-nri-volume-qos-and-drbd-935-on-talos-115-homelab-starter` | `Refs #20785` | Piraeus `2.11` (`LINSTOR 1.35.2`, `CSI 1.13.1`, `DRBD 9.3.4`) adds CSI consistency groups, per-volume I/O QoS, `maxConcurrentEvacuations`, `fsGroupPolicy: File` for RWX, OpenShift Virtualization cert, and fixes `1.33+` evacuation & snapshot HA failover bugs (K8s `>= 1.30`) | Talos Image Factory DRBD `9.3.4` extension pinning matrix; NVMe-oF vs. DRBD latency benchmarks |
| `spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026` | Fine-Grained Authorization (ReBAC / Zanzibar) & Distributed Datastores | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `spicedb-1562-trace-hygiene-and-embedded-mode-for-fleet-starter`, `spicedb-v146-to-v156-2025-2026-composable-schemas-unified-storage-distributed-query-planner-operator-v127-and-materialize-ga-2026`, `spicedb-1562-hygiene-and-openfga-authzen-gap-audit-starter` | `Refs #20785` | AuthZed Materialize hit GA (Sep 17, 2026, Dedicated + Terraform `v0.7.0`); `v1.56.2` fixed `GHSA-jf7w-wx43-32gc` (CLI-arg trace credential leak), CockroachDB memory growth, schema caching & Spanner GC window; `v1.56.0` added embedded mode; `v1.54.0` fixed caveat check security | OSS Query Planner GA timeline; embedded mode latency vs. sidecar gRPC |
| `apache-paimon-10-lsm-streaming-lakehouse-vs-iceberg-v3-hudi-10-and-ducklake-2026` | Analytical Storage, Lakehouse Table Formats & Streaming Ingestion | `databases-authz-infra` | `r2` | `2026-12-24` | `2027-06-24` | `paimon-10-vs-iceberg-v3-and-ducklake-selection-guide-for-launchpad-starter`, `ducklake-10-sql-catalog-vs-apache-iceberg-v3-2026`, `cloudflare-durable-objects-sqlite-and-r2-iceberg-2026` | `Refs #20785` | Paimon `1.0` uses LSM trees on primary-key tables for streaming CDC and publishes Iceberg metadata (deletion vectors require Iceberg v3 readers); Iceberg v4 is absorbing streaming commits & DB-metadata ideas while DuckLake & Iceberg fit R2/DuckDB better without Flink | Iceberg v4 final spec status; Paimon Rust reader maturity |

## Starter Drafts Added in `lane4-b058`

- `linstor-consistency-groups-and-evacuation-guardrails-for-talos-starter` (`r1`, refresh `2027-03-24`)
- `spicedb-1562-trace-hygiene-and-embedded-mode-for-fleet-starter` (`r1`, refresh `2027-03-24`)
- `paimon-10-vs-iceberg-v3-and-ducklake-selection-guide-for-launchpad-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane4-b059+`

- `talos-linux-114-sandboxd-image-factory-only-and-bottlerocket-tuf-2026` (Talos `1.14` `sandboxd`, `lockdown=integrity`, Image Factory-only installers & Omni version-floor policy vs. Bottlerocket TUF)
- `kuzu-embedded-graph-db-vs-falkordb-and-surrealdb-30-2026` (Embedded graph DB trade-offs for local-first & homelab workloads)
- `sidero-agent-substrate-bare-metal-omni-2026` (Sidero bare-metal provisioning, PXE/iPXE & Omni host pools)
- `cockroachdb-25-26-physical-cluster-replication-and-multi-region-raft-2026` (CockroachDB PCR, follower reads & multi-shard failover latency vs. Spanner)
