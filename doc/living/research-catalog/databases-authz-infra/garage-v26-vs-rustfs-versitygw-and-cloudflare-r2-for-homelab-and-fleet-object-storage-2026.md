# Garage `v2.6` vs. RustFS, VersityGW & Cloudflare R2 for Homelab & `fleet` Object Storage

- **Revision**: `r2` (Deep Research Promotion)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`am-catalog-promotion-124951`, promoted from `lane4-b047`)
- **Date**: `2026-12-27`
- **Next Refresh**: `2027-03-01`
- **Tracking**: `Refs #20785`

## Executive Summary

For self-hosted and hybrid S3 object storage across the Threadripper homelab, `fleet` edge nodes, and global Nix binary cache distribution, **no single S3 backend dominates all four axes** (geo-replication, POSIX pass-through, S3 API depth, and zero-egress global edge delivery). With **Garage `v2.6.0`** (released November 25, 2026) finally shipping an **official built-in Web Admin GUI** and **Helm chart (`0.10.7`)** while **Cloudflare R2** raises Standard storage pricing by **23.3%** (`$0.015` to `$0.0185 / GB-month` starting January 1, 2027), the optimal architecture for `developing-today/code` is a deliberate split: **Garage `v2.6.0`** for resilient multi-site `fleet` replication, **VersityGW** for zero-copy POSIX/ZFS exposure in the homelab, and **Cloudflare R2** strictly for public zero-egress Nix binary cache and static asset distribution.

## Architecture & Feature Comparison (Late 2026)

| Dimension                | Garage `v2.6.0` (Deuxfleurs)                                                      | RustFS                                                     | VersityGW (`versitygw`)                                                         | Rook-Ceph RGW                                                 | Cloudflare R2                                                   |
| ------------------------ | --------------------------------------------------------------------------------- | ---------------------------------------------------------- | ------------------------------------------------------------------------------- | ------------------------------------------------------------- | --------------------------------------------------------------- |
| **License & Language**   | AGPLv3 (Rust)                                                                     | Apache-2.0 (Rust)                                          | Apache-2.0 (Go)                                                                 | LGPL/GPL/Apache (C++ / Go)                                    | Managed SaaS                                                    |
| **Core Architecture**    | CRDT metadata (LMDB/SQLite) + Dynamo-style quorum over WAN; zero Raft/etcd        | Peer-to-peer S3 nodes (port 9000); MinIO-style replacement | Stateless S3 gateway directly over existing POSIX/ZFS/LINSTOR/NFS               | Full RADOS distributed object/block/file cluster              | Global managed edge object store                                |
| **Minimum Footprint**    | ~1 GB RAM, 16 GB disk (runs on ARM/Pi)                                            | ~2 GB RAM (x86_64/ARM)                                     | Minimal gateway overhead on top of existing NAS/FS                              | Heavy (multi-OSD + MON + MGR + RGW)                           | Zero self-hosted ops                                            |
| **Web Admin UI**         | **Yes** — official Web Admin GUI on port `3903` since `v2.6.0` (Nov 25, 2026)     | Yes (built-in console)                                     | CLI / admin API (gateway focus)                                                 | Ceph Dashboard                                                | Cloudflare Dashboard                                            |
| **Redundancy Model**     | Full replication (`replication_factor = 1, 2, 3`; 3x raw disk overhead)           | Single-node / erasure coding (alpha maturity in 2026)      | Delegated to underlying ZFS / RAID / LINSTOR / CephFS                           | Erasure coding or 3x replication                              | Managed multi-region durability                                 |
| **S3 Feature Depth**     | Core S3 + K2V + static website; **no Object Lock**, **no per-object/prefix ACLs** | Broad MinIO-targeted S3 API (evolving)                     | Strong S3 + `--versioning-dir` + `--object-lock-mode flock` conditional publish | Broad enterprise S3 (versioning, lifecycle, STS, Object Lock) | S3-compatible (`region = auto`), 1,024-byte keys, 5 TiB objects |
| **Kubernetes Packaging** | Official Helm chart `0.10.7` (tgz + OCI) as of Nov 2026                           | Community manifests / containers                           | Container / Helm                                                                | Rook Operator                                                 | External / Workers binding                                      |

## Deep Dive: Mechanics, Trade-Offs & Failure Modes

### 1. Garage `v2.6.0` (Nov 25, 2026): Major Milestone & LMDB Realities

- **Verified fact (Correction to stale 3P blogs)**: Garage `v2.6.0` (announced November 25, 2026) ships an **official built-in Web Admin GUI** (developed with NLnet funding by Tixie Salander) served on the admin API port (`3903` by default), authenticated with a Garage admin token, alongside an **official Helm chart (`0.10.7`)** in both standard and OCI repositories ([Garage v2.6.0 Release Blog](https://garagehq.deuxfleurs.fr/blog/2026-11-webadmin-release/)). Third-party comparisons published around the same week (e.g., [Rilavek, Nov 26, 2026](https://rilavek.com/resources/rustfs-vs-garage)) still claim Garage has no official GUI; rely on Deuxfleurs' release notes.
- **Verified fact (`v1.x` EoL)**: Garage `v1.x` (last release `v1.3.1` in January 2026) is officially **end-of-life**; security and bug fixes land exclusively on `v2.x` ([Garage v2.6.0 Release Blog](https://garagehq.deuxfleurs.fr/blog/2026-11-webadmin-release/)).
- **Verified fact (LMDB failure modes & limits)** ([Garage Configuration Reference](https://garagehq.deuxfleurs.fr/documentation/reference-manual/configuration/)):
  1. **Unclean shutdown corruption**: LMDB is the recommended default engine (since `v0.9.0`), but is prone to database corruption after a hard kill or power loss. Always set `metadata_auto_snapshot_interval` and run `replication_factor >= 2` so corrupted metadata can be rebuilt from peers.
  2. **Non-portable DB files**: LMDB binary files cannot be moved between `x86-64` and `ARM64` nodes (and 32-bit systems severely cap map size).
  3. **479-byte key ceiling**: LMDB's 511-byte internal key limit restricts S3 object keys and K2V sort keys to **479 bytes** (less than half of Cloudflare R2's 1,024-byte limit).
  4. **No native TLS on S3/Admin ports**: Both S3 (`3900`) and Admin (`3903`) serve plain HTTP; remote administration requires an HTTPS reverse proxy or WireGuard VPN to avoid plaintext admin-token exposure.
  5. **3x Storage Amplification**: Without erasure coding, storing 10 TB usable at `replication_factor = 3` consumes 30 TB raw disk.

### 2. VersityGW (`Apache-2.0`): Zero-Copy POSIX Facade & `CopyObject` Bottleneck

- **Verified fact**: VersityGW exposes existing POSIX/ZFS/LINSTOR/EOS filesystems directly over S3 without re-encoding or duplicating data, supporting `--versioning-dir`, `--sidecar`/`--nometa` metadata modes, `--enable-odirect`, `--fsync`, and `--object-lock-mode flock` for conditional `If-Match`/`If-None-Match` publish serialization ([versity/versitygw POSIX Backend Wiki](https://github.com/versity/versitygw/wiki/POSIX-Backend)).
- **Verified fact (`copy_file_range()` optimization & NFS caveat)**: `CompleteMultipartUpload` passes part files through `io.Copy` so the Linux kernel uses `copy_file_range()` (enabling zero-copy XFS/btrfs reflinks and ZFS block cloning without userspace copies). On some NFS servers `copy_file_range()` can hang, requiring `--disable-copy-file-range` ([POSIX Backend Wiki](https://github.com/versity/versitygw/wiki/POSIX-Backend)).
- **Verified fact (`CopyObject` bottleneck in `v1.11.0`, Issue `#2725`)**: Unlike `CompleteMultipartUpload`, `CopyObject` in `v1.11.0` still reads, hashes, and rewrites every byte through userspace. Contributor measurements on `v1.11.0` show a 1 GiB `CopyObject` on `tmpfs` with MD5 ETags taking **2.4–3.3 s** (58% `crypto/md5`, 24% `hash/crc64`) and a 4 GB `CopyObject` on a ZFS NAS taking **~21 s** with MD5 ETags vs. **under 3 s** (`1,400–1,800 MiB/s`) when using `--data-integrity-etag` with accelerated `CRC64NVME` ([versitygw Issue #2725, Nov 29, 2026](https://github.com/versity/versitygw/issues/2725)). This directly affects OCI container registry blob promotion on homelab ZFS.

### 3. RustFS (`Apache-2.0`): MinIO Successor Trade-Offs

- **Verified fact**: RustFS is an Apache-2.0, Rust-written peer-to-peer S3 server targeting MinIO Community Edition migrations with a built-in web console and ~2 GB RAM minimum, but remains **alpha / early-maturity software as of late 2026** ([Rilavek, Nov 26, 2026](https://rilavek.com/resources/rustfs-vs-garage); [Tamper Blog](https://tamper.one/blog/on-premises-s3-storage-solutions/)).
- **Vendor / third-party benchmark claim**: Secondary writeups cite up to **2.3x higher performance than MinIO on 4 KB payloads** ([Tamper Blog](https://tamper.one/blog/on-premises-s3-storage-solutions/)). Treat this as an unverified third-party claim until validated on local NVMe with `warp` or `s3-benchmark`.

### 4. Cloudflare R2: January 2027 Pricing Change & Operational Limits

- **Verified fact (Pricing increase effective Jan 1, 2027)** ([Cloudflare R2 Pricing Docs, Dec 15, 2026](https://developers.cloudflare.com/r2/pricing/)):
  - **Standard storage**: increasing from **\$0.015 / GB-month to \$0.0185 / GB-month** on January 1, 2027 for new pay-as-you-go accounts (existing pay-as-you-go accounts retain \$0.015 until **March 15, 2027**).
  - **Infrequent Access**: \$0.01 / GB-month storage + \$0.01 / GB data retrieval (30-day minimum storage duration).
  - **Operations**: Standard Class A = \$4.50 / million, Class B = \$0.36 / million (IA: \$9.00 / million Class A, \$0.90 / million Class B). **Internet egress remains free**.
  - **Free tier**: 10 GB-month storage, 1M Class A ops, 10M Class B ops per month.
- **Verified fact (Hard limits)** ([Cloudflare R2 Limits Docs, Dec 15, 2026](https://developers.cloudflare.com/r2/platform/limits/)): Unlimited storage/objects per bucket; 100,000 included buckets (up to 1,000,000 at \$0.10/bucket/mo); **100 Gbps** default upload/download bandwidth per account; 5 TiB max object (5 GiB single-part, 10,000 multipart parts); 1,024-byte object key length; **1 concurrent write per second to the same object key** (hot-key overwrite bottleneck).

## Decision Matrix for `developing-today/code`

1. **Choose Garage `v2.6.0`** for **multi-site `fleet` edge state, small-to-medium replicated bundles, and WAN-resilient homelab-to-VPS sync** where 1 GB RAM ARM/x86 nodes, zero Raft stalls, and the new built-in Web Admin GUI (`:3903` behind WireGuard/TLS) matter more than erasure coding or Object Lock. Enforce `metadata_auto_snapshot_interval` and keep S3 keys under 479 bytes.
2. **Choose VersityGW (`Apache-2.0`)** on the **Threadripper homelab ZFS/LINSTOR pools** whenever you need an S3 facade over existing local datasets (backups, large build artifacts, media) without 3x replication overhead—enabling `--data-integrity-etag` for faster `CopyObject` on ZFS until Issue `#2725` lands.
3. **Choose Cloudflare R2** for the **public Nix binary cache and `Launchpad` static/Wasm asset CDN** where zero-egress global distribution outweighs the March 2027 \$0.0185/GB-month storage bump (budget ~\$18.32/mo per 1 TB after the 10 GB free tier) and avoid mutating the same key >1/sec.
4. **Defer RustFS for production** until post-alpha stability and multi-node erasure-coding audits mature; keep it scoped to non-critical single-node dev/test where Apache-2.0 licensing + MinIO console parity are desired.
5. **Reserve Rook-Ceph RGW** strictly when the homelab Talos cluster already runs Ceph for RBD/CephFS and needs unified petabyte-scale erasure-coded S3 with full STS/Object Lock.

## Fact vs. Claim vs. Speculation

- **Verified facts**: Garage `v2.6.0` built-in Web Admin GUI (`:3903`), Helm chart `0.10.7`, `v1.x` EoL, LMDB 479-byte key limit / unclean-shutdown corruption / arch non-portability; VersityGW POSIX options, `copy_file_range()` multipart optimization, and `v1.11.0` `CopyObject` Issue `#2725` measurements; Cloudflare R2 \$0.0185/GB-month Jan/Mar 2027 pricing change, 100 Gbps default account bandwidth, and 1 write/sec same-key limit ([Garage Blog](https://garagehq.deuxfleurs.fr/blog/2026-11-webadmin-release/), [Garage Config Docs](https://garagehq.deuxfleurs.fr/documentation/reference-manual/configuration/), [versitygw Wiki](https://github.com/versity/versitygw/wiki/POSIX-Backend), [versitygw #2725](https://github.com/versity/versitygw/issues/2725), [R2 Pricing](https://developers.cloudflare.com/r2/pricing/), [R2 Limits](https://developers.cloudflare.com/r2/platform/limits/)).
- **Vendor / third-party claims**: RustFS "2.3x faster than MinIO on 4 KB payloads" ([Tamper Blog](https://tamper.one/blog/on-premises-s3-storage-solutions/)) and Garage 200ms+ WAN tolerance characterizations ([Rilavek](https://rilavek.com/resources/rustfs-vs-garage)) are secondary claims not independently benchmarked here.
- **Speculation / forward design**: Pairing a local **VersityGW** (ZFS) or **Garage `v2.6.0`** homelab mirror with **Cloudflare R2** as the public Nix binary cache read tier will keep monthly R2 spend minimal even after the March 15, 2027 rate increase while preserving instant LAN cache hits.

## Concrete Relevance to `developing-today/code`

- **`Fleet` & Homelab Nix Binary Cache**: Serve public Nix store `.nar` / `.narinfo` objects from **Cloudflare R2** (zero egress, immutable content-addressed keys avoid R2's 1 write/sec same-key limit), while mirroring hot builds on LAN via **Garage `v2.6.0`** (Helm `0.10.7`) or **VersityGW** over ZFS.
- **`id` & `Super`**: For `id` blob attachments and `Super` workspace snapshots, enforce object keys `<= 479 bytes` (e.g., content-addressed BLAKE3 hex paths) so payloads stay 100% portable across Garage LMDB, VersityGW POSIX, and Cloudflare R2.
- **`Launchpad` & Roc**: Host Wasm/Roc arcade cartridge bundles on Cloudflare R2 behind custom domains (up to 100 custom domains per R2 bucket) for zero-egress global delivery, with Garage `v2.6.0` static website hosting as a self-hosted sovereign fallback.

## Related Research

- Primary deep dive: [Garage S3 (`v2.0`–`v2.6.0`, 2025–2026)](./garage-s3-v20-to-v260-2025-2026-crdt-geo-distributed-object-storage-lmdb-replication-tradeoffs-and-rustfs-versitygw-2026.md)
- Homelab storage baselines: [Rook-Ceph (`1.20`–`1.21.5`) on Talos](./rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md) and [Longhorn (`v1.8`–`v1.13`) SPDK v2](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)

## Primary Sources

- [Deuxfleurs Garage — `v2.6.0` Release Notes (Web Admin GUI, Helm Chart `0.10.7`, `v1.x` EoL, Nov 25, 2026)](https://garagehq.deuxfleurs.fr/blog/2026-11-webadmin-release/)
- [Deuxfleurs Garage — Configuration Reference (LMDB Limits, Snapshots & S3 Options)](https://garagehq.deuxfleurs.fr/documentation/reference-manual/configuration/)
- [versity/versitygw — POSIX Backend Reference (GitHub Wiki)](https://github.com/versity/versitygw/wiki/POSIX-Backend)
- [versity/versitygw — Issue `#2725`: Zero-Copy `CopyObject` & `CRC64NVME` Benchmarks (Nov 29, 2026)](https://github.com/versity/versitygw/issues/2725)
- [Cloudflare R2 — Pricing & Jan/Mar 2027 Standard Storage Rate Update (Dec 15, 2026)](https://developers.cloudflare.com/r2/pricing/)
- [Cloudflare R2 — Platform Limits (Dec 15, 2026)](https://developers.cloudflare.com/r2/platform/limits/)
- [Rilavek — RustFS vs. Garage (2026 Comparison, Nov 26, 2026)](https://rilavek.com/resources/rustfs-vs-garage)
- [Tamper — On-Premises S3 Storage Solutions Comparison](https://tamper.one/blog/on-premises-s3-storage-solutions/)
