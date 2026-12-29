# SeaweedFS (`4.x`, up to `4.59`, 2025–Dec 2026): Haystack Volume Store, S3/POSIX/FUSE, Rust Volume Server, Backpressure & Post-MinIO Trade-Offs

- **Slug**: `seaweedfs-4x-2025-2026`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b048` (`research-library-lane4-b048-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [SeaweedFS `4.59` vs. Garage `v2.6`, Ceph RGW & Cloudflare R2 for Nix Cache & `atlas` Storage](./seaweedfs-459-vs-garage-26-ceph-rgw-and-cloudflare-r2-for-nix-cache-and-atlas-storage-2026.md)
  - [Garage S3 (`v2.0`–`v2.6.0`, 2025–2026) Deep Dive](./garage-s3-v20-to-v260-2025-2026-crdt-geo-distributed-object-storage-lmdb-replication-tradeoffs-and-rustfs-versitygw-2026.md)
  - [Rook-Ceph (`1.20`–`1.21.5`) on Talos](./rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md)

## 1. Executive Summary & Post-MinIO Context (2025–Dec 2026)

**SeaweedFS** is an **Apache-2.0** distributed object, blob, S3, and POSIX/FUSE filesystem originally modeled on Facebook's Haystack paper ([SeaweedFS GitHub](https://github.com/seaweedfs/seaweedfs)). Its adoption accelerated sharply across 2025–2026 after MinIO stripped admin features from its Community Edition (May 2025), halted prebuilt binaries/images (Oct 2025), entered maintenance mode (Dec 2025), **archived `minio/minio` on GitHub (Feb 14, 2026)**, and saw `minio/minio` and `minio/mc` removed from Docker Hub (Sep 2026) ([Self-Hosted S3 2026 — Rilavek](https://rilavek.com/resources/self-hosted-s3-compatible-object-storage-2026), [MinIO Alternatives Tested — Dec 23, 2026](https://www.alekseialeinikov.com/en/blog/topics/devops/minio-alternatives-rustfs-garage-seaweedfs)).

By December 2026 (`SeaweedFS 4.59`), SeaweedFS stands out as the most mature **Apache-2.0** multi-protocol alternative (S3 + POSIX/FUSE + WebDAV + HDFS) capable of handling billions of small files with O(1) disk seeks and background erasure coding — though operators must actively manage its multi-layer memory buffering under slow-disk/stalled-peer conditions.

## 2. Architecture & Storage Mechanics

### 2.1 Haystack Append-Only Volumes (O(1) Disk Seek)

- **Small Files Packed into Volumes**: Instead of creating a host-filesystem inode + metadata file per object (which bottlenecks traditional S3 gateways on tiny objects), SeaweedFS appends small objects as needles inside large volume files with **~40 bytes of on-disk metadata per file** and a **16-byte in-memory index entry per blob** ([SeaweedFS GitHub](https://github.com/seaweedfs/seaweedfs)). Large files are split into multi-MB chunks, each stored as a blob.
- **Master Out of the Read Path**: Raft-replicated `weed master` manages only volume-to-server topology (not file metadata). Clients cache volume locations and read directly from volume servers in a single disk seek — even for erasure-coded data.
- **Background Erasure Coding**: Hot writes use fast replication; warm volumes are asynchronously converted to erasure coding (e.g., 10+4 Reed-Solomon) in the background so write latency never pays synchronous EC encoding overhead.

### 2.2 Filer Metadata Layer & `weed mini` vs. `weed server`

- **Pluggable Filer Store**: Directory trees, S3 bucket/key namespaces, object tags, and POSIX attributes live in `weed filer`, backed by pluggable stores (embedded LevelDB for single node; PostgreSQL, MySQL, FoundationDB, TiKV, Cassandra, or Valkey/Redis for HA clusters). Backups must capture **both** volume data and filer metadata ([MinIO Alternatives for One Server — Dec 10, 2026](https://dev.to/thegdsks/minio-alternatives-for-one-server-rustfs-or-seaweedfs-14kd)).
- **Single-Node Entry (`weed mini`)**: `weed mini` bundles master, volume, filer, and S3 into one command and can later grow horizontally by attaching additional `weed volume` servers pointing at its master, though it remains single-master by design (multi-master HA requires separate `master`/`volume`/`filer` processes) ([SeaweedFS Discussion #9259](https://github.com/seaweedfs/seaweedfs/discussions/9259)).

### 2.3 Rust Volume Server (`weed-volume`, 2026)

SeaweedFS ships a drop-in **Rust volume server (`weed-volume`)** sharing the exact same on-disk volume format for higher throughput and lower tail latency ([SeaweedFS GitHub](https://github.com/seaweedfs/seaweedfs)). Early 2026 production testing uncovered a severe memory leak in `weed-volume 0.1.0` (tag `4.42`) where `redb`'s paged file cache grew linearly with bytes served (~3.3 GB/hr under 1 TB bulk ingest, causing 27 OOM kills in two days on 21 TB HDD hosts) ([Issue #11179](https://github.com/seaweedfs/seaweedfs/issues/11179)). Upstream fixed this in **Release `4.46`** by bounding `redb` cache per `--index` tier and checkpointing durably every 1,000 writes.

## 3. Benchmarks: Independent Dec 2026 Results vs. Vendor Claims

An independent single-node test conducted **December 23, 2026** compared `SeaweedFS 4.59`, `RustFS 1.1.0`, `Garage 2.6.0`, `VersityGW 1.12.0`, and the MinIO fork `pgsty/silo` under identical limits ([MinIO Alternatives Tested — Dec 23, 2026](https://www.alekseialeinikov.com/en/blog/topics/devops/minio-alternatives-rustfs-garage-seaweedfs)):

| Store (Dec 2026)              | 4 KiB PUT (obj/s) | 4 KiB GET (obj/s) |  Idle RAM  | Peak RAM (Load) | Recovery After Kill |
| :---------------------------- | :---------------: | :---------------: | :--------: | :-------------: | :-----------------: |
| **SeaweedFS `4.59`**          |    **12,974**     |      25,754       |  114 MiB   |  **1,691 MiB**  |        3.9 s        |
| **RustFS `1.1.0`**            |       3,723       |    **60,780**     |  174 MiB   |      Lower      |        0.4 s        |
| **VersityGW `1.12.0`**        |       5,300       |      24,406       |   44 MiB   |      Lower      |        0.4 s        |
| **Garage `2.6.0`**            |         —         |         —         | **27 MiB** |       Low       |      **0.1 s**      |
| **MinIO fork (`pgsty/silo`)** |       1,184       |      40,989       |     —      |        —        |          —          |

- **Verified Takeaway**: SeaweedFS `4.59` passed all 19 tested S3 compatibility calls (copy, batch delete, delimiter listing, user metadata, SHA-256 checksum, object tagging, conditional `If-None-Match` PUT) and crushed the MinIO fork by **~11x on 4 KiB PUTs** thanks to append-only volume packing.
- **Trade-Off**: SeaweedFS peaked at **1,691 MiB RAM** under the mixed 4 KiB + 32 MiB workload (more than the other four stores combined) and took **3.9 s** to resume answering after a hard kill.
- **Vendor / Repo Claim**: SeaweedFS's README cites single-laptop `weed benchmark` numbers of 15,700 1 KiB writes/s, 47,000 reads/s, and 3.2 GiB/s mixed S3 `warp` throughput ([SeaweedFS GitHub](https://github.com/seaweedfs/seaweedfs)) — treat as best-case local NVMe figures.

## 4. Failure Modes, Backpressure & Security

1. **Multi-Layer Unbounded Write Buffering (`#13003`, Nov 25, 2026)**: When a disk or peer stalls under heavy parallel S3 uploads, every tier (S3 gateway → filer → volume server) historically buffered upload payloads in RAM, especially because `concurrent*LimitMB` defaulted to `0` (unlimited) since `#7712` ([Issue #13003](https://github.com/seaweedfs/seaweedfs/issues/13003)). Late-2026 mitigations include a stall watchdog for upload connections (`#12003`), bounded S3/filer upload-slot waits returning `503 SlowDown` (`#12496` → `#12559`), and hedged chunk reads retrying alternate locations on `429` (`#12917`), though operators should still enforce explicit upload concurrency limits and container `MemoryMax` guardrails.
2. **Filer Metadata Single Point of Failure**: Losing the filer metadata store orphans volume blobs unless backed up in sync or backed by an HA store (PostgreSQL/FoundationDB/TiKV).
3. **Rapid Release Cadence & Security**: SeaweedFS cuts releases very frequently (reaching `4.59` by Dec 2026) and requires reading intermediate changelogs before jumping tags; monitor CVEs such as high-severity `CVE-2026-100413` affecting `4.0+` ([CyberStrike CVE-2026-100413](https://cyberstrike.io/cve/CVE-2026-100413/)).

## 5. Cross-Platform, Wasm & Android Implications

- **Server & FUSE**: Pure-Go binary (+ optional Rust `weed-volume`) runs on Linux (`x86_64`/`aarch64`), macOS, and Windows; POSIX `weed mount` requires Linux/macOS FUSE.
- **Wasm / Android**: Clients interact over standard S3 HTTPS or HTTP filer APIs; no embedded Wasm/Android server target.

## 6. Concrete Relevance to `developing-today/code`

- **Cloudflare / Nix Binary Cache & `atlas` Bulk Blobs**: Nix NAR/narinfo stores are classic **high-small-file-count** workloads where SeaweedFS's Haystack append-only packing (12.9k 4 KiB PUT/s) and background erasure coding shine over MinIO-style per-object files or Garage's 3x replication overhead.
- **Homelab Guardrails**: Deploy on Threadripper/Talos with explicit `concurrentUploadLimitMB`, `MemoryMax` cgroup caps, and PostgreSQL (or FoundationDB) backing `weed filer` rather than embedded LevelDB once moving past single-node `weed mini`.

## 7. Primary Citations

- [SeaweedFS GitHub Repository & Architecture Overview](https://github.com/seaweedfs/seaweedfs)
- [SeaweedFS Issue #13003 — S3, Filer & Volume Unbounded Buffering Audit (Nov 25, 2026)](https://github.com/seaweedfs/seaweedfs/issues/13003)
- [SeaweedFS Issue #11179 — Rust Volume Server `redb` Memory Leak & `4.46` Fix (Sep 2026)](https://github.com/seaweedfs/seaweedfs/issues/11179)
- [SeaweedFS Discussion #9259 — `weed mini` vs. `weed server` (Apr 2026)](https://github.com/seaweedfs/seaweedfs/discussions/9259)
- [MinIO Alternatives Tested: RustFS vs. Garage vs. SeaweedFS (Dec 23, 2026)](https://www.alekseialeinikov.com/en/blog/topics/devops/minio-alternatives-rustfs-garage-seaweedfs)
- [Self-Hosted S3 Storage 2026: RustFS, SeaweedFS, Garage & Ceph (Rilavek)](https://rilavek.com/resources/self-hosted-s3-compatible-object-storage-2026)
- [MinIO Alternatives in 2026 (BlazingCDN, Dec 7, 2026)](https://blog.blazingcdn.com/en-us/minio-alternatives-in-2026-seaweedfs-garage-ceph-and-rustfs)
- [MinIO Alternatives for One Server: RustFS or SeaweedFS (Dec 10, 2026)](https://dev.to/thegdsks/minio-alternatives-for-one-server-rustfs-or-seaweedfs-14kd)
- [CVE-2026-100413 — SeaweedFS High-Severity Advisory](https://cyberstrike.io/cve/CVE-2026-100413/)
