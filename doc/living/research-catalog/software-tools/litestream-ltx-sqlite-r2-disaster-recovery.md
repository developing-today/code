# Litestream v0.5.x, LTX Replication & VFS Read Replicas on Cloudflare R2

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

**Litestream v0.5.x** modernizes continuous SQLite disaster recovery by replacing earlier WAL-segment archives with immutable, tiered **LTX** transaction files streamed to S3-compatible object storage such as **Cloudflare R2**. Combined with the **Litestream VFS** loadable SQLite extension, read-only consumers can now query replicated SQLite databases directly from object storage on demand without downloading a full database snapshot first.

## Verified Mechanics & Operational Findings

### 1. Tiered LTX Compaction Architecture

- **Immutable Transaction Levels**: Litestream captures SQLite WAL page changes as immutable LTX files organized into compaction levels: `L0` (raw transaction IDs / frequent sync intervals) → `L1` / `L2` (compacted intermediate ranges) → `L9` (full point-in-time snapshot) ([Litestream Issue #976](https://github.com/benbjohnson/litestream/issues/976)).
- **Cloudflare R2 Configuration**: S3-compatible replicas targeting Cloudflare R2 require `force-path-style: true` alongside tuned `sync-interval` and retention settings.

### 2. Production Bug & Fix: R2 L0 Retention / `DeleteObjects` Accumulation

- **Incident Profile**: In **Litestream v0.5.x** running on **Talos Linux 1.10.7** + **Kubernetes 1.33.5** with **Cloudflare R2**, operators hit an L0 cleanup defect where R2 accumulated **3,710 files (~9 GB)** for an **8.9 MB** SQLite database because remote L0 deletion fell behind local compaction ([Litestream Issue #976](https://github.com/benbjohnson/litestream/issues/976)).
- **Resolution**: Fixed in **PR #981**, which restored remote L0 pruning on R2 and reduced remote object count to **427 files** (closely tracking the **484** local files).
- **Operational Takeaway**: Always pin Litestream v0.5.x builds containing PR #981 (or newer) when targeting Cloudflare R2, and monitor R2 bucket object count and total bytes against local SQLite file size to catch silent compaction or `DeleteObjects` drift early.

### 3. Litestream VFS Read Replicas

- **On-Demand Page Fetching**: The Litestream VFS (`vfs=litestream`) is a read-only loadable SQLite extension that fetches database pages directly from object storage (S3, Cloudflare R2, GCS, Azure, NATS, or SFTP) on demand without a full local restore ([Litestream VFS Guide](https://litestream.io/guides/vfs/)).
- **Build & Runtime Constraints**:
  - Requires **Go 1.26+** with **CGO** enabled to compile the loadable extension.
  - Automatically detects SQLite page sizes from **512 to 65,536 bytes** directly from LTX file headers.
  - Strictly **read-only**; all writes must still go through the single primary SQLite writer.
- **High-Value Use Cases**:
  - **BI & Ad-Hoc Reporting**: Query production SQLite state from analytics jobs without touching the primary pod's IOPS.
  - **Automated DR Verification Drills**: Run `PRAGMA integrity_check;` or smoke queries against the R2 LTX stream continuously to prove backups are readable.
  - **Point-in-Time / Time-Travel Reads**: Inspect historical states bounded by the primary's configured L0/compaction retention window ([Litestream VFS Guide](https://litestream.io/guides/vfs/)).

## Comparison: Litestream LTX vs. Turso/libSQL Replication

| Dimension                | Litestream v0.5.x (LTX + R2 + VFS)                                       | Turso / libSQL ([Turso/libSQL](../software-tools/turso-libsql.md))                                            |
| ------------------------ | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| Replication Transport    | Asynchronous immutable LTX files over S3/R2 object storage               | Native Hrana / embedded-replica WAL frames ([Hrana & SQLite WAL](../protocols-standards/hrana-sqlite-wal.md)) |
| Primary Goal             | Zero-ops backup, PITR, DR drills, and read-only object-store VFS queries | Low-latency multi-region edge read replicas and managed SQLite fleet                                          |
| Infrastructure Footprint | Single SQLite file + sidecar/embedded replicator + R2 bucket             | `sqld` primary + edge replicas or managed Turso control plane                                                 |

## Related Catalog Entries

- [LTX Immutable SQLite Transaction Log Format (Starter Draft)](../protocols-standards/ltx-sqlite-immutable-transaction-log-format.md)
- [Hrana & SQLite WAL Protocol](../protocols-standards/hrana-sqlite-wal.md)
- [Turso & libSQL](../software-tools/turso-libsql.md)
- [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)

## Sources

- [Litestream GitHub Issue #976 — L0 retention / Cloudflare R2 file accumulation (Jan 8, 2026)](https://github.com/benbjohnson/litestream/issues/976)
- [Litestream Documentation — VFS Read Replicas Guide](https://litestream.io/guides/vfs/)
