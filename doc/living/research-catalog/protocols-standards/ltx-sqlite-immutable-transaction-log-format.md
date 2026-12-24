# LTX: Immutable SQLite Transaction Log Format

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

**LTX** is the binary file format introduced by the Litestream/superfly ecosystem to represent deterministic, checksummed ranges of SQLite page updates (`minTXID`..`maxTXID`). Unlike raw SQLite WAL files—which are mutable ring buffers tied to a single host—LTX files are immutable, self-describing (encoding page sizes from 512 to 65,536 bytes in headers), compactable across tiers (`L0` → `L1`/`L2` → `L9`), and safe to cache and serve directly from object storage for on-demand VFS reads ([Litestream VFS Guide](https://litestream.io/guides/vfs/)).

## Research Questions for `r2` Promotion

1. **Binary Header, Page Frame & Trailer Layout**: Document exact header fields (magic, flags, page size, commit count, `minTXID`/`maxTXID`, timestamp, pre-apply checksum) and CRC-64/ISO post-apply checksum verification.
2. **Compaction & Snapshot Invariants**: Specify how overlapping `L0` files merge into `L1`/`L2` and `L9` snapshots while preserving point-in-time recovery and preventing orphan accumulation on S3/R2 ([Litestream Issue #976](https://github.com/benbjohnson/litestream/issues/976)).
3. **Random-Access Indexing for VFS**: Analyze how Litestream VFS locates the latest page version across LTX levels without downloading full snapshots.
4. **Interoperability**: Compare LTX against libSQL/Hrana WAL frame streaming ([Hrana & SQLite WAL](../protocols-standards/hrana-sqlite-wal.md)).

## Related Catalog Entries

- [Litestream v0.5.x, LTX & VFS Read Replicas on R2](../software-tools/litestream-ltx-sqlite-r2-disaster-recovery.md)
- [Hrana & SQLite WAL Protocol](../protocols-standards/hrana-sqlite-wal.md)

## Initial Sources

- [Litestream Documentation — VFS Read Replicas Guide](https://litestream.io/guides/vfs/)
- [Litestream GitHub Issue #976](https://github.com/benbjohnson/litestream/issues/976)
