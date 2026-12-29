# Research Library Status Tracker — Lane 4 Batch `b057`

- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b057`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Completed & Refreshed in `lane4-b057`

| Slug                                                                                | Category                                                      | Lane                    | Status           | Last Researched | Next Refresh | Related Items                                                                                                                                                                                                         | Issue / Tracking | Key Takeaways                                                                                                                                                                                                                                                  | Gaps                                                                   |
| ----------------------------------------------------------------------------------- | ------------------------------------------------------------- | ----------------------- | ---------------- | --------------- | ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| `minio-2026-archival-fallout-and-self-hosted-s3-migration-playbook-2026`            | Distributed Object Storage & Lakehouse Infrastructure         | `databases-authz-infra` | `r2`             | `2026-12-24`    | `2027-06-24` | `post-minio-s3-migration-and-verification-checklist-for-homelab-starter`, `garage-s3-v20-to-v260-2025-2026-crdt-geo-distributed-object-storage-lmdb-replication-tradeoffs-and-rustfs-versitygw-2026`                  | `Refs #20785`    | `minio/minio` archived read-only Apr 25, 2026 (Docker Hub removed, zero security patches); RustFS hit Apache-2.0 1.0 GA Sep 16, 2026; SeaweedFS & Garage lead proven homelab/VPS S3 replacements with `rclone` count/size verification                         | RustFS `1.0+` long-term durability soak benchmarks                     |
| `sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026`  | Immutable Linux, Bare-Metal Kubernetes & Fleet Control Planes | `databases-authz-infra` | `r2`             | `2026-12-24`    | `2027-06-24` | `omni-115-host-pools-etcd-ca-rotation-and-siderolink-psk-starter`, `talos-115-hypervisor-and-omni-115-vs-incusos-and-kubevirt-for-homelab`                                                                            | `Refs #20785`    | Omni `1.14–1.15.1` (Nov–Dec 2026) added FIPS 140-3 binaries, rolling `RotateEtcdCA`, Kubernetes-less Host Pools + Talos VMs, SideroLink WireGuard PSKs, first-boot private CAs, SMART disk health, and mandatory `--role` RBAC fix                             | Talos `1.15` VM live-migration parity vs. KubeVirt/XCP-ng              |
| `spanner-graph-algorithms-data-boost-gql-and-cockroachdb-dec-2026-lts-refresh-2026` | Multi-Shard Distributed & Graph Databases                     | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24`    | `2027-06-24` | `spanner-graph-data-boost-algorithms-vs-self-hosted-for-atlas-starter`, `google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026` | `Refs #20785`    | Spanner Graph added zero-ETL ISO GQL algorithms (`ModularityClustering`, `PageRank`) on isolated Data Boost compute with direct write-back (Jun 2026) and `QueryData` NL-to-GQL (Nov 2026); CockroachDB shipped `v25.4.24 LTS` & `v26.2.15 LTS` (Dec 16, 2026) | Independent Data Boost cost/latency benchmarks on `atlas`-sized graphs |

## Starter Drafts Added in `lane4-b057`

- `post-minio-s3-migration-and-verification-checklist-for-homelab-starter` (`r1`, refresh `2027-03-24`)
- `omni-115-host-pools-etcd-ca-rotation-and-siderolink-psk-starter` (`r1`, refresh `2027-03-24`)
- `spanner-graph-data-boost-algorithms-vs-self-hosted-for-atlas-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane4-b058+`

- `apache-paimon-10-vs-hudi-10-and-iceberg-v4-streaming-lakehouse-2026` (Streaming lakehouse table formats vs. DuckLake 1.1)
- `linstor-13x-drbd-93-and-piraeus-operator-late-2026-refresh` (LINBIT LINSTOR/DRBD storage replication & Talos Linux integration)
- `authzed-spicedb-materialized-and-zanzibar-consistency-tokens-2026` (ZedToken/New Enemy mitigation & AuthZed Materialize benchmarks)
- `sidero-agent-substrate-on-omni-bare-metal-2026` (Running sandboxed AI agent infrastructure on bare-metal Talos/Omni Host Pools)
