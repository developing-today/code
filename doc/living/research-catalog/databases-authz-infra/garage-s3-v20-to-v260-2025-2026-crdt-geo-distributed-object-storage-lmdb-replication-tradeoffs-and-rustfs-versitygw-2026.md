# Garage S3 (`v2.0`–`v2.6.0`, 2025–2026): CRDT Geo-Distributed Object Storage, LMDB Metadata, Replication Trade-Offs & Post-MinIO Alternatives

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`lane4-b047`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Garage HQ — Official Releases](https://garagehq.deuxfleurs.fr/_releases.html)
  - [Artifact Hub — Garage `2.6.0` Helm Chart & Configuration Reference (Nov 24, 2026)](https://artifacthub.io/packages/helm/charts-derwitt-dev/garage)
  - [FAUN.dev — Garage vs. RustFS Object Storage Comparison (2026)](https://faun.dev/toolbox/garage-vs-rustfs/)
  - [ProductImpossible — Self-Hosted S3 After MinIO: Garage & VersityGW (Apr 26, 2026)](https://productimpossible.com/articles/self-hosted-s3-after-minio/)
  - [Matthieu Daniel-Thomas — Geo-Replicated Garage S3 Homelab Deployment (Mar 30, 2026)](https://matthieudaniel-thomas.fr/blogs/garage/)

## Executive Summary

**Garage** (built by the French non-profit collective Deuxfleurs, licensed **AGPL-3.0**) emerged after MinIO's May 2025 licensing/community inflection as the leading lightweight, **geo-distributed S3-compatible object store** for small-to-medium self-hosted clusters. Following `v2.0` (June 2025), Garage maintained a steady, non-breaking 2026 release cadence—**`v2.2.0` (Jan 24, 2026)**, **`v2.3.0` (Apr 16, 2026)**, **`v2.4.2` (Sep 8, 2026)**, **`v2.5.0` (Oct 26, 2026)**, and **`v2.6.0` (Nov 24, 2026)**—delivering consensus-free **CRDT metadata replication**, LMDB/SQLite metadata engines, dynamic admin tokens, Kubernetes/Nomad discovery, and Gateway API `HTTPRoute` integration.

## Architecture: Consensus-Free CRDTs Over WAN Links

Unlike Raft-backed object or block stores that stall when WAN links partition or spike in latency, Garage puts **zero synchronous consensus protocol in the request path**:

- **CRDT Metadata Layer**: Cluster metadata (buckets, keys, object indices) converges via Conflict-free Replicated Data Types stored locally in **LMDB** (default `db_engine = "lmdb"`, with optional automated `metadata_auto_snapshot_interval`). Garage `v2.6.0` fixed a CRDT merge-operator edge case with zero breaking changes from `v2.2.0`.
- **Quorum Read-After-Write (`consistency_mode = "consistent"`)**: Objects are split into hashed, deduplicated blocks (default **`block_size = 1 MiB`**) replicated across geographically tagged zones (default `replication_factor = 3`). Even if one physical site goes offline, remaining nodes serve reads/writes without losing availability.
- **Zero External Dependencies**: Deploys as a single binary across heterogeneous, modest hardware (e.g., 3 low-power nodes with 8 GB RAM and multi-TB drives across separate sites), with built-in Prometheus metrics, OpenTelemetry tracing, and Kubernetes/Nomad peer discovery.

## Hard Trade-Offs vs. RustFS & Versity S3 Gateway (2026)

| Dimension           | Garage (`v2.6.0`)                                                                                                     | RustFS (2026)                                              | Versity S3 Gateway (`versitygw`)                             |
| :------------------ | :-------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------- | :----------------------------------------------------------- |
| License             | **AGPL-3.0**                                                                                                          | **Apache 2.0**                                             | **Apache 2.0**                                               |
| Redundancy Model    | **Full block duplication** (3x raw disk at RF=3; no erasure coding)                                                   | Distributed S3 object storage                              | POSIX filesystem facade (ZFS/EXT4/CephFS handles redundancy) |
| WAN Geo-Replication | First-class (CRDTs, no Raft in request path)                                                                          | Standard cluster focus                                     | Delegated to underlying filesystem/replication               |
| S3 API Gaps         | Missing **Object Lock**, bucket versioning, ACLs, bucket policies, S3 SSE, tagging, notifications (`501`); SigV4 only | Broader S3 compatibility (versioning, STS, SSE, lifecycle) | POSIX-mapped S3 gateway (files stay browsable via `ls`)      |

Key operational caveats for Garage:

1. **3x Storage Amplification**: Full duplication is inexpensive on local homelab disks, but costly on metered cloud block storage at multi-TB scale.
2. **No S3 Object Lock**: Backup tools like `restic` or `Kopia` cannot enforce bucket-level WORM ransomware immutability on Garage.
3. **AGPL-3.0 Scope**: Harmless for internal self-hosting, but requires compliance review if modified and exposed as a hosted multi-tenant service.

## Relevance to `developing-today/code`

Garage `v2.6.0` fits cleanly as a **multi-site homelab backup & Nix/artifact cache S3 tier** (mirroring Cloudflare R2 for local/LAN reads and TrueNAS/homelab off-site replication) without the RAM/CPU weight of Rook-Ceph RGW—while **VersityGW** or **RustFS** remain better fits whenever S3 Object Lock, bucket versioning, or Apache 2.0 embedding is required.

## Related Research

- Starter synthesis: [Garage `v2.6` vs. RustFS, VersityGW & Cloudflare R2 for Homelab & `fleet` Object Storage](./garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md)
- Homelab storage comparisons: [Rook-Ceph (`1.20`–`1.21.5`) on Talos](./rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md) and [Longhorn (`v1.8`–`v1.13`) SPDK v2](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)
