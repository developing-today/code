# SeaweedFS `4.59` vs. Garage `v2.6`, Ceph RGW & Cloudflare R2 for Nix Cache & `atlas` Storage

- **Slug**: `seaweedfs-459-vs-garage-ceph-r2-starter`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b048` (`research-library-lane4-b048-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [SeaweedFS (`4.x`, up to `4.59`, 2025–Dec 2026) Deep Dive](./seaweedfs-4x-2025-2026-haystack-volume-s3-posix-rust-volume-server-backpressure-and-post-minio-tradeoffs-2026.md)
  - [Garage S3 (`v2.0`–`v2.6.0`, 2025–2026) Deep Dive](./garage-s3-v20-to-v260-2025-2026-crdt-geo-distributed-object-storage-lmdb-replication-tradeoffs-and-rustfs-versitygw-2026.md)
  - [Garage `v2.6` vs. RustFS, VersityGW & Cloudflare R2](./garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md)
  - [Rook-Ceph (`1.20`–`1.21.5`) on Talos](./rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md)

## Decision Matrix for `developing-today/code`

| Dimension                      | SeaweedFS `4.59`                                                  | Garage `v2.6.0`                                | Ceph RGW (`Rook 1.21`)                             | Cloudflare R2                                   |
| :----------------------------- | :---------------------------------------------------------------- | :--------------------------------------------- | :------------------------------------------------- | :---------------------------------------------- |
| **License**                    | Apache 2.0                                                        | AGPLv3                                         | LGPL / GPL                                         | Managed SaaS                                    |
| **Redundancy**                 | Replication + background Erasure Coding                           | Replication only (3x overhead)                 | Synchronous Erasure Coding / Replication           | Managed multi-AZ                                |
| **Small-Object Write Profile** | Excellent (12.9k 4 KiB PUT/s; Haystack packing)                   | Modest; WAN-tolerant CRDT metadata             | Moderate; requires bucket-index sharding           | Global edge, zero egress                        |
| **RAM & Ops Footprint**        | 114 MiB idle, up to 1.7 GiB burst; separate filer DB for HA       | Ultra-light (27 MiB idle, 0.1 s recovery)      | Heavy (16+ GiB RAM/OSD host, 3+ nodes, 10 GbE)     | Zero ops                                        |
| **Best Fit**                   | Local Nix binary cache mirror, `atlas` high-file-count + POSIX/S3 | Geo-distributed homelab/edge S3 on small nodes | Full enterprise S3 (Object Lock, versioning) + RBD | Public Nix binary cache & zero-egress artifacts |

## Next Steps

1. Keep **Cloudflare R2** as the public zero-egress Nix binary cache origin, and evaluate **SeaweedFS `4.59`** (with bounded `concurrentUploadLimitMB` and PostgreSQL filer) as the LAN/homelab build-artifact and `atlas` media tier where background EC beats Garage's 3x storage tax.
