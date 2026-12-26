---
title: "SlateDB v0.12.1–v0.18.1 (2026): Rust Object-Storage LSM-Tree, Writer Fencing, Distributed & Incremental Compaction, ObjectStoreMirror, and Cloudflare R2 Economics for Fleet & id"
category: "databases-authz-infra"
lane: "research-library-lane4"
batch: "research-library-lane4-b089-v1"
status: "active"
last_verified: "2026-12-25"
refs:
  - "#20785"
---

# SlateDB `v0.12.1`–`v0.18.1` (2026): Rust Object-Storage LSM-Tree, Writer Fencing, Distributed & Incremental Compaction, `ObjectStoreMirror`, and Cloudflare R2 Economics for `fleet` & `id`

## Executive Summary

[SlateDB](https://slatedb.io/) ([`slatedb/slatedb`](https://github.com/slatedb/slatedb/releases)) is an open-source, embedded Rust log-structured merge-tree (LSM) key-value storage engine built directly on top of object storage via the Rust `object_store` crate (`0.14.2`: AWS S3, Cloudflare R2, GCS, Azure Blob, Garage, SeaweedFS, MinIO). Instead of persisting WALs and SSTables to local block devices or replicated NVMe volumes, SlateDB writes immutable WAL batches, L0 SSTables, Sorted Runs (SRs), and CAS-protected manifests straight to object storage—offering a **zero-disk architecture** that eliminates cross-AZ block-storage replication traffic and local PVC management for single-writer or partitioned KV workloads ([SlateDB Introduction](https://slatedb.io/docs/get-started/introduction/)).

Between `v0.12.1` (April 15, 2026) and `v0.18.1` (November 7, 2026), SlateDB matured rapidly across six major fronts ([`slatedb/slatedb` Releases](https://github.com/slatedb/slatedb/releases)):

1. **Zero-Copy Clones, Unions & Rescaling (`v0.13.0`)**: Manifest projection, `external_dbs` unioning, and O(1) split/merge rescaling without copying underlying SSTables.
2. **Distributed Compaction (RFC 0025), Parallel Subcompactions (RFC 0028), and Incremental Compaction (RFC 0035) (`v0.14.0`–`v0.18.0`)**: Decouples the single-committer Compaction Coordinator from stateless Compaction Workers with heartbeats and job reclamation, while cutting compaction tail latency.
3. **`slatedb-mirror` (`ObjectStoreMirror`, RFC 0034) & Shared Foyer (`v0.22.6`) Hybrid Caches (`v0.17.0`–`v0.18.1`)**: Deprecates `CachedObjectStore` in favor of a dedicated local object mirror plus per-DB hybrid memory/NVMe block caching.
4. **Pluggable WAL & Live CDC Streaming (RFC 0030) (`v0.16.0`)**: Exposes `SlateDbWalIterator` for live change-data capture and optional separate-bucket WAL isolation.
5. **Hardened Correctness & Deterministic Simulation Testing (DST)**: Added `DbIteratorRangeTracker` (fixing phantom reads and write skew for `SNAPSHOT` / `SERIALIZABLE_SNAPSHOT` transactions), epoch-checked manifest acquisition (`#2153`), post-WAL-replay writer ownership validation (`#2231`), `zstd 0.14.3` clearing `RUSTSEC-2026-0391/0398/0403/0410`, and critical fixes for union-clone compaction data loss (`#2132`) and panic-induced corruption (`#2181`).
6. **UniFFI 0.31 Multi-Language Bindings**: Replaced `slatedb-c` with UniFFI bindings for Go, Java, Python, and Node/Bun (`@slatedb/uniffi`) running background tasks on a multithreaded Tokio runtime.

For `developing-today/code`, SlateDB provides a compelling **stateless-compute storage tier** on Cloudflare R2 or self-hosted Garage/SeaweedFS for partitioned KV state, durable streams (as used by [`s2-lite`](https://github.com/s2-streamstore/s2)), and DuckLake/graph metadata catalogs—complementing (not replacing) DRBD/LINSTOR for POSIX databases and Turso/Litestream for SQLite.

---

## Architecture: Zero-Disk LSM-Tree, Writer Fencing & Compaction

### 1. Single-Writer Ownership & Zombie Fencing Protocol

SlateDB is strictly **single-writer per database prefix** with **multiple concurrent readers** (`DbReader`). Scaling writes horizontally requires partitioning the keyspace across independent SlateDB prefixes with explicit pod/leader ownership (e.g., Kubernetes leases or consistent hashing).

To prevent split-brain corruption from zombie writers, SlateDB combines two object-store primitives ([SlateDB: What if S3 Were Your Only Disk?](https://blog.renatocron.com/slatedb-what-if-s3-were-your-only-disk/); [SlateDB Releases](https://github.com/slatedb/slatedb/releases)):

- **Monotonic Writer Epoch (CAS Manifest)**: When a new writer opens a database, it increments `writer_epoch` in `ManifestV2` using object-store conditional writes (`If-None-Match` on numbered manifest objects). Any writer holding an older epoch is logically fenced.
- **Zero-Byte WAL Fence Object**: Because an existing zombie writer might still attempt to upload the next sequential WAL file before polling the manifest, the new writer immediately writes an empty zero-byte fence object at the next WAL sequence number. The zombie's conditional PUT fails immediately, halting writes.
- **Conditional Boundary Updates (`If-Match`)**: GC boundary files (RFC 0026) are the only objects replaced in place, using HTTP `If-Match` with quoted `ETag` matching. All SSTables and Sorted Runs are immutable and ULID-named, which guarantees local block caches can never serve a stale block for an existing object key.

### 2. Write Path, Durability Latency vs. Object-Store API Cost

Every `put()` writes to an in-memory MemTable and WAL buffer and returns a `WriteHandle`; callers either await durability (`handle.await_durable().await`) or batch asynchronously ([`slatedb` Crate Docs `0.18.1`](https://docs.rs/slatedb/latest/slatedb/config/struct.Settings.html)):

- **`flush_interval`**: Controls how often the WAL buffer is flushed as an object-store PUT. Shorter intervals cut durability latency at the cost of higher PUT spend; longer intervals amortize PUTs across hundreds of keys.
- **`l0_sst_size_bytes`**: Controls when frozen MemTables flush to L0 SSTables. Secondary (`DbReader`) clients read L0+ manifests by default (unless configured to tail the WAL), so larger L0 thresholds reduce PUTs and SST count while increasing WAL replay time on crash recovery and reader freshness lag.
- **Separate WAL Store**: SlateDB (and adopters like [`s2-lite`](https://github.com/s2-streamstore/s2)) can place the WAL in a separate low-latency bucket or local directory while keeping L0/compacted SRs in standard S3/R2.

### 3. Distributed, Sub-Partitioned & Incremental Compaction

In SlateDB's LSM design, compacted SSTables live in full-keyspace **Sorted Runs (SRs)** ([RFC 0002: Compaction](https://slatedb.io/rfcs/0002-compaction/)). In 2026, SlateDB evolved compaction from a single in-process executor into a decoupled distributed pipeline ([RFC 0025: Distributed Compaction](https://slatedb.io/rfcs/0025-distributed-compaction/)):

- **Coordinator vs. Workers**: A single Compaction Coordinator validates schedules and commits `.manifest` updates (`Submitted` → `Scheduled` → `Running` → `Compacted` → `Completed`/`Failed`), preserving the single-writer manifest invariant while stateless Compaction Workers execute heavy merge/recompression jobs with heartbeats and automatic timeout reclamation.
- **Parallel Subcompactions (RFC 0028) & Incremental Compaction (RFC 0035)**: Splits large L0/SR merges into parallel key-range subcompactions and supports incremental compaction progress, directly mitigating L0 admission backpressure on hot segments.

---

## Release Arc (`v0.12.1` → `v0.18.1`, Apr–Nov 2026)

| Release                 | Date                  | Headline Storage, Compaction, Caching & Safety Milestones                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| :---------------------- | :-------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.12.1`**           | Apr 15, 2026          | Replaced `slatedb-c` with **UniFFI `0.31`** bindings (Go, Java, Python, Node `@slatedb/uniffi` with OIDC trusted publishing); `SsTableView` multi-range indirection; `Ttl::ExpireAt`; `MetricsRecorder` (RFC 0021) + `InstrumentedObjectStore`; parallel L0 flushes; removed `wal_object_store_uri` from `ManifestV2`.                                                                                                                                                                                                                                                                         |
| **`v0.13.0`–`v0.13.1`** | May 15 & 27, 2026     | **Zero-copy Rescaling** (clone/union/project over manifests + `external_dbs`); **Segment-oriented compaction (RFC 0024)**; **Cache Manager (RFC 0023)** with targeted `warm_sst` / `evict_cached_sst`; **GC Boundary Files (RFC 0026)**; rewritten **DST harness** with operation interleaving, fault injection, and writer fencing audits; Dropbox & HelixDB listed as adopters.                                                                                                                                                                                                              |
| **`v0.14.0`–`v0.15.0`** | Jun 25 – Jul 29, 2026 | **Distributed Compaction (RFC 0025)** Phases 3–5 (Coordinator/Worker split, heartbeats, reclamation, metrics); **Parallel Subcompactions (RFC 0028)**; `DbIteratorRangeTracker` fixing phantom reads & write skew for transactional isolation; `l0_ulid_cutoff` manifest invariant; `object_store 0.14`; multithreaded Tokio runtime in UniFFI bindings; write-amplification & L0 flush-stall metrics.                                                                                                                                                                                         |
| **`v0.16.0`**           | Aug 31, 2026          | **Pluggable WAL & live CDC streaming (RFC 0030)** (`SlateDbWalIterator`); universal `ManifestV2`; Tokio cooperative yields (`consume_budget`) in SST/compaction loops; `benchmark.slatedb.io` nightly Warp ARM runs; Prisma & Lixray listed as adopters.                                                                                                                                                                                                                                                                                                                                       |
| **`v0.17.0`**           | Sep 29, 2026          | Streaming L0 flush blocks (no full-SST RAM buffering); concurrent point-lookup source probing; per-DB block-cache evacuation on shared **Foyer (`v0.22.6`)** hybrid caches; `DbBuilder::with_write_runtime`; `object_store 0.14.2` multipart retries; key size raised to `u32::MAX`; `slatedb.read.*` tracing spans; RFC 0033 (`CachedObjectStore` rewrite) & RFC 0034 (local mirroring).                                                                                                                                                                                                      |
| **`v0.18.0`–`v0.18.1`** | Nov 2 & 7, 2026       | **`slatedb-mirror` (`ObjectStoreMirror`, RFC 0034)** superseding deprecated `CachedObjectStore`; **Incremental Compaction (RFC 0035)**; **Epoch-checked Manifest Acquisition (`#2153`)** & post-WAL-replay writer ownership check (`#2231`); **Two-Phase Checkpoint API (`#2084`)**; `O(log n)` MemTable seeks; inline single-block SST fetches & `ReadOptions::max_concurrent_sources`; `zstd 0.14.3` clearing `RUSTSEC-2026-0391/0398/0403/0410`; critical fixes for **union-clone compaction data loss (`#2132`)** and **panic-induced DB corruption (`#2181`)**; Atomix listed as adopter. |

Source: [`slatedb/slatedb` Releases](https://github.com/slatedb/slatedb/releases).

---

## Economics, Benchmarks & Failure Modes

### 1. Object-Storage Cost Math (S3 vs. Cloudflare R2)

- **AWS S3 Standard baseline (`docs.rs` `0.18.1`)**: A continuous `100ms` WAL `flush_interval` costs roughly **\$130/month** in PUT requests alone, with write durability latency equal to `100ms` plus object-store round-trip time ([`slatedb::config::Settings`](https://docs.rs/slatedb/latest/slatedb/config/struct.Settings.html)).
- **Cloudflare R2 measured workload (Oct 2026)**: A real-world non-production workload migrated from DigitalOcean Spaces to **Cloudflare R2** batched ~214 keys per upload across 1.67 million log objects, yielding a total request bill of **~\$45/month** at R2 list prices—versus an estimated **~\$7,000/month** if written unbatched as one object per key (358M PUTs/week at \$4.50/M PUTs) ([Sorted Runs: SlateDB on R2](https://blog.renatocron.com/slatedb-what-if-s3-were-your-only-disk/)).
- **Zero-disk deduplication model (Aug 2026)**: Modeling 530M daily 90-byte checksum entries (~44.4 GiB working set) showed SlateDB avoids dedicated cross-AZ replicated block volumes or RAM-only Redis clusters, trading cold-read latency for hybrid memory/NVMe caching ([HDFC Bank Tech Hub](https://hdfcbanktechhub.com/how-a-zero-disk-architecture-changed-the-cost-model-for-deduplicating-530-million-daily-replication-106c947aef26)).

### 2. Operational Failure Modes & Caveats

1. **Bucket Lifecycle Rule Hazard**: Never attach a blanket S3/R2 object-expiration lifecycle rule (e.g., "delete objects after 24 hours") to an active SlateDB prefix—it will delete live manifests, WALs, or compacted SSTs still referenced by the active database. Always delegate expiration to SlateDB's own Garbage Collector and TTLs.
2. **Pre-1.0 Velocity on New Features**: Core KV, WAL, and standard compaction are heavily DST-tested, but brand-new capabilities carry higher risk—for example, `v0.18.0` fixed a union-clone compaction data-loss bug (`#2132`) and a panic-induced corruption bug (`#2181`). Pin releases and gate upgrades on integration tests.
3. **Single-Threaded Binding Wedges**: Earlier `@slatedb/uniffi` (`0.13.1`) builds could wedge under sustained load in single-threaded JS runtimes like Bun ([Issue `#1813`](https://github.com/slatedb/slatedb/issues/1813)); `v0.15.0+` moved background tasks onto a multithreaded Tokio runtime (`#1819`).
4. **Cold-Read Latency**: Without `FoyerHybridCache` or `ObjectStoreMirror`, cold point lookups hit object-store RTTs (tens of milliseconds). Configure bloom filters, `ObjectStoreMirror`, and `FoyerHybridCache` for latency-sensitive read paths.

---

## Concrete Relevance to `developing-today/code`

- **`fleet` & Talos Kubernetes (Zero-PVC Stateful Services)**: For partitioned KV indexes, durable event streams (e.g., `s2-lite`), or ephemeral-compute services running on Talos Linux, SlateDB backed by **Cloudflare R2** or self-hosted **Garage / SeaweedFS** eliminates DRBD/LINSTOR PVC provisioning and cross-node volume failover while keeping fast failover via writer fencing.
- **`id` & `launchpad` (Partitioned Edge/Backend State)**: Where workloads need embedded Rust KV + `SNAPSHOT`/`SERIALIZABLE_SNAPSHOT` transactions + zero-copy branching/cloning for preview environments, SlateDB pairs cleanly with R2—whereas SQLite relational workloads remain better served by [Litestream v0.5 / Turso / Cloudflare D1](./litestream-05-ltx-vfs-read-replicas-and-supabase-turso-acquisition-vs-cloudflare-d1-for-id-launchpad-and-fleet-2026.md).
- **`atlas` (Graph & Lakehouse Catalogs)**: Adopters like HelixDB and MoraineDB (DuckLake catalog on S3) prove SlateDB as a durable Rust metadata/KV substrate underneath embedded graph engines ([LadybugDB vs. HelixDB/SlateDB](./kuzu-archival-ladybugdb-vs-helixdb-slatedb-embedded-graph-2026.md)) and lakehouse catalogs ([DuckLake 1.0 vs. Iceberg v3](./ducklake-10-sql-catalog-vs-apache-iceberg-v3-2026.md)).
- **Verification Craft**: SlateDB's investment in deterministic simulation testing (DST) with operation interleaving, fault injection, and writer-fencing invariants mirrors the engineering bar established by [FoundationDB 7.3–8.0](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md).

---

## Related Research Catalog Entries

- [Garage v2.6 vs. RustFS, VersityGW, and Cloudflare R2 for Homelab and Fleet Object Storage (2026)](./garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md)
- [Litestream 0.5 LTX VFS Read Replicas and Supabase/Turso Acquisition vs. Cloudflare D1 for `id`, `launchpad`, and `fleet` (2026)](./litestream-05-ltx-vfs-read-replicas-and-supabase-turso-acquisition-vs-cloudflare-d1-for-id-launchpad-and-fleet-2026.md)
- [FoundationDB 7.3 to 8.0: Deterministic Simulation, PTree MVCC, Sharded RocksDB, and Version Vectors (2026)](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md)
- [DuckLake 1.0 SQL Catalog vs. Apache Iceberg v3 (2026)](./ducklake-10-sql-catalog-vs-apache-iceberg-v3-2026.md)
- [Kuzu Archival: LadybugDB vs. HelixDB/SlateDB Embedded Graph (2026)](./kuzu-archival-ladybugdb-vs-helixdb-slatedb-embedded-graph-2026.md)

## Primary Sources

- [GitHub Releases: `slatedb/slatedb` (`v0.12.1`–`v0.18.1`)](https://github.com/slatedb/slatedb/releases)
- [SlateDB Official Site & Documentation](https://slatedb.io/)
- [SlateDB RFC 0002: Compaction](https://slatedb.io/rfcs/0002-compaction/)
- [SlateDB RFC 0025: Distributed Compaction](https://slatedb.io/rfcs/0025-distributed-compaction/)
- [Docs.rs: `slatedb::config::Settings` (`v0.18.1`, Nov 7, 2026)](https://docs.rs/slatedb/latest/slatedb/config/struct.Settings.html)
- [Sorted Runs: SlateDB — What if S3 Were Your Only Disk? (Oct 9, 2026, Cloudflare R2 cost analysis)](https://blog.renatocron.com/slatedb-what-if-s3-were-your-only-disk/)
- [`s2-streamstore/s2`: Durable Streams API built on SlateDB](https://github.com/s2-streamstore/s2)
- [GitHub Issue `#1813`: `@slatedb/uniffi` single-threaded runtime wedge (Jun 17, 2026)](https://github.com/slatedb/slatedb/issues/1813)
