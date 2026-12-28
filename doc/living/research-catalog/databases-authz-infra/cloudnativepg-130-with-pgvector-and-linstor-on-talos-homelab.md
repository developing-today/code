# `CloudNativePG 1.30` / `1.31` with `pgvector` Image Catalog & LINSTOR on Talos Homelab

- **Status**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
  - [kubernetes-135-in-place-resize-and-gateway-api-migration-for-talos.md](./kubernetes-135-in-place-resize-and-gateway-api-migration-for-talos.md)
  - [drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)
  - [../infra-and-databases/spicedb-v156-rebac-schema-and-postgres-datastore-for-super-and-fleet.md](../infra-and-databases/spicedb-v156-rebac-schema-and-postgres-datastore-for-super-and-fleet.md)

## 1. Summary & Production Baseline (`1.30.3` / `1.31.0`, Dec 2026)

Since the `r1` starter draft, **CloudNativePG `1.31.0` and `1.30.3` shipped on December 10, 2026**—the first minor release since CNPG became a CNCF Incubating project ([`cloudnative-pg.io/releases/cloudnative-pg-1-31.0-released/`](https://cloudnative-pg.io/releases/cloudnative-pg-1-31.0-released/)). Together with `1.29` OCI Image Catalog extensions and `1.30`'s primary `Lease` and `DatabaseRole` CRD, **`1.31.0`** directly resolves every open question for our Talos Threadripper homelab serving `Fleet`, `Super`, and `SpiceDB`:

- **Zero-Restart Vertical Scaling**: `.spec.resourcesUpdateStrategy: inPlace` (new in `1.31.0`, requiring Kubernetes `1.33+`) resizes PostgreSQL instance Pods via `pods/resize` with **zero restart and zero switchover** when only container CPU/memory requests/limits change.
- **Safer `Lease` Failover & Lossless Switchover**: `1.31.0` builds on `1.30`'s primary `Lease` with faster partition failover timing (`leaseDurationSeconds` starts immediately on failover), lossless switchover holding promotion until the target replica catches up to `cnpg.io/position`, automatic exclusion of diverged replicas (`ReplicaDiverged` event + `cnpg_collector_replicas_diverged` metric), and failure-domain-aware synchronous replication (`podFailureDomainKeys` / `nodeFailureDomainKeys`).
- **Storage Topology**: Use **local non-replicated NVMe PVCs** (`OpenEBS LocalPV` or **1-replica LINSTOR local NVMe** with `topologySpreadConstraints` / `podAntiAffinity`) rather than 3-way DRBD block replication underneath synchronous PostgreSQL streaming, preventing double-replication write amplification and DRBD split-brain recovery hazards.

## 2. Answering the Three Open `r2` Questions

### 2.1 Local NVMe vs. Multi-Replica LINSTOR/DRBD Storage

| Storage Strategy for CNPG                                       | Write Amplification                                                | Failover & Recovery Model                                                                          | Split-Brain Risk                                                | Recommendation for Talos Homelab                                            |
| --------------------------------------------------------------- | ------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- | --------------------------------------------------------------------------- |
| **Local NVMe (`OpenEBS LocalPV` or 1-Replica `LINSTOR` Local)** | **1×** (Postgres WAL streaming handles HA replication)             | CNPG promotes hot standby via `Lease` + quorum; failed node's PVC is recreated from basebackup/WAL | Handled at Postgres layer (`Lease` + `ReplicaDiverged` fencing) | **Preferred** for 3-instance HA CNPG clusters (`Fleet`, `Super`, `SpiceDB`) |
| **3-Replica `LINSTOR`/DRBD Block Volume + 3-Instance CNPG**     | **3× block × 3× Postgres** (severe NVMe wear & fsync tail latency) | Double failover layers can race during node rotation                                               | High (DRBD split-brain + Postgres timeline divergence)          | **Avoid** (anti-pattern for replicated CNPG)                                |
| **2-Replica `LINSTOR`/DRBD + Single-Instance CNPG**             | **2×** block only                                                  | Pod reschedules onto surviving DRBD replica                                                        | Moderate (requires DRBD quorum tiebreaker)                      | Acceptable only for tiny dev/scratch single-pod Postgres instances          |

Pair local NVMe PVCs with **separate WAL volumes** (`.spec.walStorage`) on NVMe and **CNPG `1.31`'s `nodeFailureDomainKeys`** in `.spec.postgresql.synchronous` so synchronous standbys always land on distinct physical Threadripper nodes.

### 2.2 Enforcing the `CVE-2026-44477` Floor & Barman Cloud Plugin Lockstep in GitOps

- **Mandatory Floor**: `CVE-2026-44477` (Critical, CVSS `9.4` in the metrics exporter) plus a failover data-safety bug were fixed in `1.28.3` / `1.29.1` ([CNPG 1.28–1.30 Deep Dive](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)). Pin GitOps (Flux `HelmRelease`) to **`>= 1.31.0`** (or **`>= 1.30.3`** if staying on the `1.30` branch) and add a Kyverno/ValidatingAdmissionPolicy check rejecting operator images below that floor.
- **Barman Cloud CNPG-I Plugin Lockstep**: Because backup/restore lives out-of-tree in the **Barman Cloud CNPG-I plugin** (supporting `restore_job` and `wal` protocols to S3/Cloudflare R2; [CNPG Replica Clusters Docs](https://cloudnative-pg.io/docs/current/replica_cluster/)), pin the operator chart and `plugin-barman-cloud` chart in the same GitOps `Kustomization` directory with explicit version digests, and test PITR recovery via a periodic `Standalone Replica Cluster` (`.spec.replica.enabled: true` + optional `.spec.replica.minApplyDelay` delayed replica to protect against accidental `DELETE`/`UPDATE` without `WHERE`).

### 2.3 Zero-Restart In-Place Pod Resize (`CNPG 1.31.0` + `Kubernetes 1.35`)

- **Verified Answer**: CNPG `1.30` did **not** yet have native in-place resize; **CNPG `1.31.0` (Dec 10, 2026)** added `.spec.resourcesUpdateStrategy: inPlace` (default `recreate`, requiring Kubernetes `1.33+`).
- When only container CPU/memory resources change on a Talos Kubernetes `1.35` cluster ([Kubernetes 1.35 In-Place Resize Guide](./kubernetes-135-in-place-resize-and-gateway-api-migration-for-talos.md)), CNPG patches the `pods/resize` subresource with **no Pod restart and no primary switchover** (automatically falling back to recreate if an immutable Pod field also changed).
- **PostgreSQL `shared_buffers` Caveat**: While the container cgroup memory limit grows/shrinks live without restarting PostgreSQL, PostgreSQL itself still requires a restart to change `shared_buffers` (fixed at postmaster startup). Use `inPlace` resize immediately to absorb `work_mem`/OS page-cache spikes or shrink idle memory headroom, and schedule `shared_buffers` retuning during planned rolling switchovers.

## 3. Declarative `pgvector` Extensions, Roles & Observability (`1.30`–`1.31`)

- **OCI `pgvector` Image Catalog (`1.29+`)**: Mount `pgvector` as an immutable OCI extension volume via `ImageCatalog` / `ClusterImageCatalog` instead of maintaining custom Dockerfiles—matching Talos Linux's immutable image hygiene.
- **Fully Declarative Roles & Privileges (`1.30`–`1.31`)**:
  - `DatabaseRole` CRDs (`1.30+`) now support operator-generated and rotated passwords (`password` stanza → `kubernetes.io/basic-auth` `Secret`) plus per-role client certificate lifetimes (`duration` / `renewBefore` in `clientCertificate`) in `1.31.0`.
  - `Database` CRDs (`1.31.0`) add `.spec.permissions` (`CONNECT`, `CREATE`, `TEMPORARY`) and schema-level `USAGE`/`CREATE` grants—eliminating post-provision SQL bootstrap scripts for `Fleet`, `Super`, and `SpiceDB`.
- **Native OTLP Log Export (`1.31.0`)**: Operator, instance manager, and PgBouncer export structured PostgreSQL and `PGAudit` logs directly via OTLP (gRPC/HTTP + TLS) using standard `OTEL_*` environment variables without slowing PostgreSQL.

## 4. Failure Modes & Operational Guardrails

1. **Switchover Hold on Lagging Async Replicas (`1.31.0`)**: Planned switchovers wait until the target replica reaches the previous primary's `cnpg.io/position` on the `Lease`; operators can either wait, cancel via `kubectl cnpg promote --force`, or explicitly drop the position annotation to accept data loss. (Unplanned failovers are never held back.)
2. **PostgreSQL 19 & Extension ABI Alignment**: `1.31.0` adds PostgreSQL 19 support; verify the `pgvector` OCI extension image major-version tag matches the cluster's PostgreSQL major version before upgrading.
3. **Barman Cloud R2 S3-Compatibility Quirks**: Verify S3 checksum/multipart settings against Cloudflare R2 during dry-run restores before relying on R2 as the sole PITR archive.

## 5. Cross-Platform, Wasm & Android Implications

- CNPG runs strictly server-side on Linux Kubernetes (`amd64`/`arm64` on Talos). Browser Wasm and Android clients (`id`, `Launchpad`, `Super`) never connect directly to Postgres; they authenticate via `id`/`Kanidm` to `Fleet`/`Super` APIs backed by PgBouncer + `DatabaseRole` mTLS client certificates.

## 6. Concrete Relevance to `developing-today/code`

- **`Fleet` & `Super`**: Provision separate `Database` + `DatabaseRole` CRDs (with rotated secrets/mTLS certs and zero hand-written SQL grants) on a 3-node local-NVMe CNPG `1.31.0` cluster, using OCI `pgvector` Image Catalog extensions for `Super` semantic retrieval.
- **`SpiceDB` (ReBAC AuthZ)**: Run `SpiceDB` against a dedicated CNPG `1.31.0` `Database` with `nodeFailureDomainKeys` synchronous replication so authorization tuples survive single-node hardware failure without DRBD write amplification ([SpiceDB v1.56 Postgres Datastore](../infra-and-databases/spicedb-v156-rebac-schema-and-postgres-datastore-for-super-and-fleet.md)).
- **`id` & `Launchpad`**: Export `PGAudit` + operator logs via `1.31.0` OTLP into homelab observability, and archive WAL/basebackups via the Barman Cloud CNPG-I plugin to Cloudflare R2 (mirroring `id`'s off-cluster disaster-recovery posture).
- **`Roc`**: Unrelated to `Roc` game clients directly, though `ROC Arcade` leaderboard/metadata services hosted on `Fleet` inherit the same CNPG `1.31.0` Postgres + PgBouncer pool.

## 7. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: CloudNativePG `1.31.0` and `1.30.3` shipped December 10, 2026 (`cloudnative-pg.io/releases/cloudnative-pg-1-31.0-released/`, `postgresql.org`); `1.31.0` adds `.spec.resourcesUpdateStrategy: inPlace` (requiring Kubernetes `1.33+`, default `recreate`), `Lease`-based lossless switchover (`cnpg.io/position`), diverged replica exclusion (`ReplicaDiverged`, `cnpg_collector_replicas_diverged`), `podFailureDomainKeys`/`nodeFailureDomainKeys` synchronous replication, OTLP log export (`OTEL_*`), `DatabaseRole` generated passwords + client cert `duration`/`renewBefore`, `Database`/schema `.spec.permissions`, and PostgreSQL 19 support; `1.28.3`/`1.29.1` fixed `CVE-2026-44477` (CVSS `9.4`); Barman Cloud runs out-of-tree as a CNPG-I plugin (`cloudnative-pg.io/docs/current/replica_cluster/`).
- **Vendor / Project Claims**: CNPG `1.31.0` release notes state that OTLP log export "never slows PostgreSQL down" and that `inPlace` resource updates avoid restarts/switchovers when only container resources change (`cloudnative-pg.io`).
- **Speculation / Engineering Judgement**: Using 1-replica `LINSTOR` local NVMe (or `OpenEBS LocalPV`) with separate WAL volumes instead of 3-way DRBD beneath CNPG avoids double-replication write amplification and DRBD split-brain hazards; exact `pgbench` fsync latency and `pgvector` HNSW QPS on the Threadripper Talos cluster should be benchmarked once deployed.

## 8. Primary Citations

- [CloudNativePG — `1.31.0` and `1.30.3` Release Announcement (Dec 10, 2026)](https://cloudnative-pg.io/releases/cloudnative-pg-1-31.0-released/)
- [PostgreSQL News — CloudNativePG `1.31.0` and `1.30.3` Released (Dec 10, 2026)](https://www.postgresql.org/about/news/cloudnativepg-1310-and-1303-released-3480/)
- [CloudNativePG Docs — Replica Clusters, Delayed Replicas & Barman Cloud CNPG-I Plugin](https://cloudnative-pg.io/docs/current/replica_cluster/)
- [CloudNativePG — Official Releases Index (`1.26`–`1.31`)](https://cloudnative-pg.io/releases/)
