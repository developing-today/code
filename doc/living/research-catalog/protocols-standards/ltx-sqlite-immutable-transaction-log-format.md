# LTX: Immutable SQLite Transaction Log Format

- **Slug**: `ltx-sqlite-immutable-transaction-log-format`
- **Status**: `r2` (promoted from `r1` starter draft)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b014-v1`)
- **Last Verified**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking**: `Refs #20785`

## 1. Executive Summary

**LTX (Lite Transaction File)**—specified in `superfly/ltx` (format **version 3**, updated in PR `#92`)—is an immutable, big-endian, checksummed binary container for contiguous ranges of SQLite page updates (`MinTXID`..`MaxTXID`) ([superfly/ltx README](https://github.com/superfly/ltx/blob/main/README.md)). Unlike SQLite's mutable WAL ring buffer, LTX files are content-addressable, LZ4-block-compressed per page, self-indexed via a trailing varint page index for byte-range random access, and verified end-to-end with a **CRC-64/ISO** file checksum computed over **decompressed** page data. Paired with **Litestream v0.5.x** tiered compaction (`L0` → `L1`/`L2` → `L9`) and the **Litestream VFS** (`vfs=litestream`, `v0.5.17+`), LTX turns S3/Cloudflare R2 into a zero-restore, on-demand read-replica fabric for SQLite ([Read Replicas with VFS](https://litestream.io/how-it-works/vfs/), [VFS Extension Reference](https://litestream.io/reference/vfs/)).

## 2. Binary Layout Specification (Format Version 3)

An LTX file consists of **four sequential sections** using **big-endian** fixed-width integers ([superfly/ltx README](https://github.com/superfly/ltx/blob/main/README.md)). Crucially, **LTX files carry no on-disk format version field**: both version 2 and version 3 use the `LTX1` magic bytes, so readers must know the format version out of band.

### 2.1 Header (100 Bytes)

| Offset | Size (Bytes) | Field              | Semantics                                                                                                                            |
| :----- | :----------- | :----------------- | :----------------------------------------------------------------------------------------------------------------------------------- |
| `0`    | `4`          | `Magic`            | `LTX1` (shared across format v2 and v3; no version byte)                                                                             |
| `4`    | `4`          | `Flags`            | Bit 1 (`0x00000002`, `HeaderFlagNoChecksum`) disables DB pre/post-apply checksum tracking (sets both to `0`); all other bits invalid |
| `8`    | `4`          | `PageSize`         | SQLite database page size in bytes (`512`–`65536`)                                                                                   |
| `12`   | `4`          | `Commit`           | Database size in pages after applying this LTX file                                                                                  |
| `16`   | `8`          | `MinTXID`          | Minimum transaction ID represented by this file                                                                                      |
| `24`   | `8`          | `MaxTXID`          | Maximum transaction ID represented by this file                                                                                      |
| `32`   | `8`          | `Timestamp`        | Milliseconds since Unix epoch                                                                                                        |
| `40`   | `8`          | `PreApplyChecksum` | Rolling DB checksum before applying file (`0` for snapshot or `HeaderFlagNoChecksum`)                                                |
| `56`   | `8`          | `WALSize`          | WAL segment size (`0` for a journal)                                                                                                 |
| `64`   | `4`          | `WALSalt1`         | First WAL salt (`0` for a journal or compaction)                                                                                     |

_(Remaining bytes in the fixed 100-byte header cover WAL offset/salt metadata and reserved zero-padded space as defined in `superfly/ltx`.)_

### 2.2 Page Block (Ascending Page-Number Order)

- **Version 2 vs. Version 3 Frame Header**: Version 2 used a 4-byte page header with no flags or compressed-size prefix. Version 3 uses a **6-byte page header** (page number + 2-byte flags) followed by a **4-byte `CompressedSize`** when bit 0 (`0x0001`, `PageHeaderFlagSize`) is set, then `N` bytes of **LZ4 block-compressed** page data that must decompress to exactly `Header.PageSize` bytes ([superfly/ltx README](https://github.com/superfly/ltx/blob/main/README.md)).
- **Legacy Frame Heuristic**: Within v3, decoders treat `PageHeaderFlagSize` as a per-frame heuristic (not a format version field) and fall back to unsized LZ4 frames if unset. All other page-header flag bits are invalid.
- **Block Terminator**: A **6-byte zero page header** (no size prefix or payload) terminates the page block.

### 2.3 Page Index (Random-Access Directory)

Immediately after the 6-byte zero page header sits a sorted list of entries—one per page in ascending page-number order—each encoded as **three consecutive unsigned varints**:

1. `PageNumber`
2. `AbsoluteByteOffset` of the page frame from byte `0` of the LTX file
3. `EncodedFrameSize` (including its 6-byte header, optional 4-byte size prefix, and LZ4 payload)

A zero `PageNumber` varint terminates the list, followed by an **8-byte big-endian unsigned integer** recording the total byte length of the varint entries (including the zero terminator, excluding the 8-byte size field itself) ([superfly/ltx README](https://github.com/superfly/ltx/blob/main/README.md)).

### 2.4 Trailer (16 Bytes) & Checksum Invariant

- **Offset `0` (8 bytes)**: `PostApplyChecksum` — expected SQLite database checksum after applying this file.
- **Offset `8` (8 bytes)**: `FileChecksum` — **CRC-64/ISO** checksum computed over: (a) the 100-byte header, (b) for every page, its stored page header + optional size prefix + **decompressed** page bytes (not raw compressed LZ4 bytes), (c) the 6-byte zero terminator, (d) all page-index bytes including terminator and 8-byte size, and (e) the trailer's `PostApplyChecksum` ([superfly/ltx README](https://github.com/superfly/ltx/blob/main/README.md)).
- **Why Hashing Decompressed Data Matters**: Two different valid LZ4 encoders producing different compressed byte streams for identical page data yield the same `FileChecksum` (provided size/index metadata match), decoupling logical integrity verification from compressor implementation details. Even when `HeaderFlagNoChecksum` disables DB-state tracking, `FileChecksum` remains mandatory.

## 3. Tiered Compaction & VFS Random-Access Mechanics

### Compaction Hierarchy (`L0` → `L1`/`L2` → `L9`)

- **Immutable Merge**: Litestream emits frequent `L0` files per sync interval, compacts overlapping `TXID` ranges into intermediate `L1`/`L2` files, and maintains full point-in-time `L9` snapshots. When pages are overwritten across merged `L0` files, compaction retains only the latest page version per `pgno` while updating `Commit`, `PreApplyChecksum`, and `PostApplyChecksum`.
- **R2 Orphan Prevention**: Production operators on Talos Linux + Kubernetes + Cloudflare R2 hit an `L0` pruning defect in early Litestream `v0.5.x` where R2 accumulated **3,710 files (~9 GB)** for an **8.9 MB** DB; **PR #981** restored remote `DeleteObjects` pruning to 427 remote vs. 484 local files ([Litestream Issue #976](https://github.com/benbjohnson/litestream/issues/976), [Companion `r2`](../software-tools/litestream-ltx-sqlite-r2-disaster-recovery.md)).

### Litestream VFS (`vfs=litestream`) Two-Index Snapshot Isolation

1. **Restore Plan & Index Ingestion**: On open, the VFS locates a contiguous LTX chain, fails fast on TXID gaps, auto-detects `PageSize` (`512`–`65536` bytes), and reads only the trailing Page Index from each LTX file (closing streams promptly to bound file descriptors). It rewrites page 1 in memory to report `DELETE` journal mode so SQLite treats the replica as a read-only rollback-journal database ([Read Replicas with VFS](https://litestream.io/how-it-works/vfs/), [VFS Reference](https://litestream.io/reference/vfs/)).
2. **Two-Index Isolation**: To avoid blocking primary writes or corrupting active readers, the VFS keeps a **Main Index** (`pgno -> LTX offset`) for active read transactions and a **Pending Index** for newly polled LTX entries. When a reader releases its shared lock, Pending merges atomically into Main and invalidates affected LRU cache pages (`CacheSize` default `10 MB`, `PollInterval` default `1s`; configurable per connection via URI params in `v0.5.17+` and observable via `PRAGMA litestream_lag`) ([VFS Reference](https://litestream.io/reference/vfs/)).
3. **Streaming Hydration**: Optional local hydration streams LTX files one by one onto local disk with bounded RAM (`Index -> Remote LTX` → `Remote LTX + cache` → `Local file`), keeping reads local once hydrated ([Read Replicas with VFS](https://litestream.io/how-it-works/vfs/)).

## 4. Interoperability: LTX vs. Hrana / libSQL WAL Streaming

| Dimension               | LTX + Litestream VFS                                                              | Hrana + libSQL / Turso Embedded Replicas                                                                      |
| :---------------------- | :-------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------ |
| Primary transport       | Pull-based immutable object-storage files (S3 / R2 / GCS / Azure / NATS / SFTP)   | Push/pull HTTP/2 pipelining & WebSocket SQL/WAL frame streaming ([Hrana & SQLite WAL](./hrana-sqlite-wal.md)) |
| Write model             | Strictly single-writer primary; VFS replicas are read-only                        | Single-writer WAL forwarding, plus Turso `tursodb` preview `BEGIN CONCURRENT` row-level MVCC                  |
| Cold-start replica cost | O(page indexes) only—no full DB download required for point lookups               | Embedded replicas sync WAL frames locally; HTTP Hrana avoids local file entirely                              |
| Latency profile         | +5–50 ms over local disk in same region for uncached pages; sequential scans hurt | Sub-ms local reads on embedded replicas; 1 RTT for remote Hrana SQL                                           |
| Checksum & compaction   | Built-in CRC-64/ISO over decompressed pages + `L0`..`L9` compaction               | Protocol-level frame sequencing + server-managed WAL checkpoints                                              |

## 5. Failure Modes & Cross-Platform / Wasm / Android Implications

- **Out-of-Band Format Version Coupling**: Because `LTX1` magic is shared between v2 and v3 with no version header field, mixing legacy v2 writers with v3-only readers (or vice versa) causes silent misparsing or decode errors ([superfly/ltx README](https://github.com/superfly/ltx/blob/main/README.md)). Pin producer/consumer versions together.
- **Long-Held Read Transactions**: Holding a VFS read transaction open during sustained writes grows the Pending Index linearly (~60,000 entries at 1,000 writes/sec over 60s) ([Read Replicas with VFS](https://litestream.io/how-it-works/vfs/)).
- **CGO & Runtime Constraints**: Compiling `vfs=litestream` requires **Go 1.26+ with CGO** (`litestream-vfs` npm package bundles prebuilt shared libraries; Node `sqlite3` requires `SQLITE_USE_URI=1` to avoid creating literal `file:replica.db?vfs=litestream` files) ([VFS Reference](https://litestream.io/reference/vfs/)).
- **Wasm & Android Implications**: The Go/CGO loadable extension does not run directly inside browser Wasm or Cloudflare Workers (`workerd`), nor is it turnkey on Android without custom NDK CGO cross-compilation. However, because LTX v3's 100-byte header, LZ4 blocks, and varint page index are compact and simple, a pure-Rust (`no_std`/Wasm/Android) LTX v3 reader using HTTP `Range` requests against Cloudflare R2 is straightforward to implement.

## 6. Epistemic Classification

- **Verified Facts**:
  - LTX v3 has a 100-byte big-endian header, `LTX1` magic shared with v2 (no on-disk version field), 6-byte page headers + 4-byte `CompressedSize` (`PageHeaderFlagSize = 0x0001`) + LZ4 block payloads, 6-byte zero terminator, varint triple page index + 8-byte index size, and 16-byte trailer with CRC-64/ISO `FileChecksum` over decompressed page data ([superfly/ltx README](https://github.com/superfly/ltx/blob/main/README.md)).
  - Litestream VFS (`v0.5.17+`) defaults to `1s` poll interval and `10 MB` LRU cache, supports per-connection URI tuning, exposes `PRAGMA litestream_lag`, rewrites page 1 to `DELETE` journal mode, and uses Main + Pending two-index snapshot isolation ([Read Replicas with VFS](https://litestream.io/how-it-works/vfs/), [VFS Reference](https://litestream.io/reference/vfs/)).
  - Litestream `v0.5.x` R2 `L0` retention bug (3,710 files / ~9 GB for 8.9 MB DB) was fixed in PR #981 ([Litestream Issue #976](https://github.com/benbjohnson/litestream/issues/976)).
- **Vendor / Documentation Claims**:
  - Same-region VFS reads typically add 5–50 ms over local disk; 1,000 writes/sec over a 60s open read transaction accumulates ~60,000 Pending Index entries ([Read Replicas with VFS](https://litestream.io/how-it-works/vfs/)).
- **Speculation**:
  - A pure-Rust LTX v3 HTTP-Range reader for Wasm/Workers and Android NDK would eliminate the Go/CGO dependency for `id` and Launchpad edge read replicas while reusing R2 LTX buckets written by Litestream.

## 7. Concrete Relevance to `developing-today/code`

- **`id`**: LTX v3's content-addressed, CRC-64/ISO-verified immutable page diffs offer a clean snapshot/backup transport for `id`'s local SQLite metadata stores to Cloudflare R2 without locking active writers.
- **Roc & ROC Arcade**: Read-only game catalog indexes, leaderboards, or asset manifests compiled into SQLite can be published as compacted `L9` LTX snapshots on R2 and queried on demand by edge/BI workers without shipping multi-GB DB images.
- **Launchpad**: Ephemeral preview environments and CI analytics jobs can attach `vfs=litestream` (pinned `>= v0.5.17` with PR `#981`) directly to R2 buckets for zero-restore read-only clones of staging SQLite databases.
- **Super**: Complementary to `Super`'s primary Postgres/CNPG tier—edge or per-tenant SQLite sidecars can replicate durably to R2 via LTX while `Super` handles multi-tenant transactional coordination.
- **Fleet**: Homelab and cloud agents can share read-only SQLite telemetry/research indexes over R2 via LTX + `PRAGMA litestream_lag` freshness checks, avoiding central DB connection-pool exhaustion.

## 8. Related Catalog Entries

- [Litestream v0.5.x, LTX & VFS Read Replicas on R2](../software-tools/litestream-ltx-sqlite-r2-disaster-recovery.md)
- [Hrana & SQLite WAL Protocol](../protocols-standards/hrana-sqlite-wal.md)

## 9. Primary Citations

- [`superfly/ltx` Format Version 3 Specification (`README.md`, PR `#92`)](https://github.com/superfly/ltx/blob/main/README.md)
- [Litestream — How It Works: Read Replicas with VFS](https://litestream.io/how-it-works/vfs/)
- [Litestream — VFS Extension Reference (`v0.5.17+`, URI params, `PRAGMA litestream_lag`)](https://litestream.io/reference/vfs/)
- [Litestream Documentation — VFS Read Replicas Guide](https://litestream.io/guides/vfs/)
- [Litestream GitHub Issue #976 (R2 L0 Retention & PR #981 Fix)](https://github.com/benbjohnson/litestream/issues/976)
