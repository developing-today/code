# Garage `v2.6` vs. RustFS, VersityGW & Cloudflare R2 for Homelab & `fleet` Object Storage

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`lane4-b047`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

For self-hosted S3 storage in the Threadripper homelab and `fleet` edge nodes (Nix binary cache mirrors, backups, static bundles), when does **Garage `v2.6.0`** win over **RustFS**, **Versity S3 Gateway (`versitygw`)**, **Rook-Ceph RGW**, and **Cloudflare R2**?

## Decision Matrix (Initial)

- **Choose Garage `v2.6.0`** when you want **WAN/multi-site geo-replication** across heterogeneous low-power nodes with zero Raft consensus stalls, simple LMDB metadata snapshots, and native K8s Gateway API routing—and can accept 3x storage replication + no S3 Object Lock.
- **Choose VersityGW (`Apache 2.0`)** when bytes already live on a local ZFS/LINSTOR/POSIX filesystem and you want an S3 facade without copying or re-encoding files.
- **Choose RustFS (`Apache 2.0`)** or **Cloudflare R2** when full S3 compatibility (versioning, SSE, STS) or zero-egress global CDN distribution (Nix binary cache) is the primary requirement.

## Related Research

- Primary deep dive: [Garage S3 (`v2.0`–`v2.6.0`, 2025–2026)](./garage-s3-v20-to-v260-2025-2026-crdt-geo-distributed-object-storage-lmdb-replication-tradeoffs-and-rustfs-versitygw-2026.md)
- Homelab storage baselines: [Rook-Ceph (`1.20`–`1.21.5`) on Talos](./rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md) and [Longhorn (`v1.8`–`v1.13`) SPDK v2](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)
