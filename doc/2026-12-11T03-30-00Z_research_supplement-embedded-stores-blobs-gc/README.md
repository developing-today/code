# Embedded KV Stores, Multi-Tenant Blob Deduplication & Fenced GC Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md` — §1.2 (Backend Family Deep Dive) and §4.4–4.5 (Cross-World Deduplication vs Privacy & Safe Garbage Collection of Unreferenced Blobs, `IDEA-0450`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced engine mechanics and concrete ID design annotations (`B1`–`B3`).

## 1. Embedded Storage Engine Trade-Offs (`redb`, LMDB, RocksDB)

Track B §1.2 and Track H §1.1 compare embedded engines backing ID's `SPO`/`POS`/`OSP` triple indexes behind `IDEA-0014` store ports. Upstream engine documentation sharpens the exact operational trade-offs across copy-on-write (COW) B-trees and log-structured merge (LSM) trees:

- **`redb`** ([`cberner/redb`](https://github.com/cberner/redb)): Pure-Rust ACID copy-on-write B-tree with zero-copy reads, MVCC snapshots, and single-writer serialization. Because COW B-trees never overwrite live pages in place, concurrent readers never block the writer—but long-lived read transactions pin old page generations and prevent free-page reuse until closed, and heavy random churn requires periodic compaction (`Database::compact`) to reclaim fragmented pages.
- **LMDB** ([`symas.com/mdb`](https://www.symas.com/mdb)): Memory-mapped COW B+tree with wait-free reads and a single writer. LMDB avoids page-cache double buffering by mapping the database file directly into process virtual address space, which delivers fast reads on small/medium datasets but requires a pre-sized virtual `mapsize` and exposes processes to `SIGBUS` or virtual-address pressure when hundreds of separate per-world DBs are mapped simultaneously.
- **RocksDB** ([`RocksDB Overview`](https://github.com/facebook/rocksdb/wiki/RocksDB-Overview)): LSM-tree key-value store tuned for write-heavy workloads via in-memory `MemTable`s, sequential WAL appends, and background leveled/universal compaction into immutable `SSTable`s. LSMs absorb bursty writes far better than COW B-trees at the cost of background compaction I/O, higher space/read amplification on point lookups without tuned Bloom filters, and C++/FFI operational complexity.

## 2. Two-Phase Reachability & Packfile Garbage Collection (`git gc`, `multi-pack-index`)

Track B §4.5 specifies a two-phase fenced sweep (`reference_generation.rs` + `graph_gc.rs`) with `ReferenceIntent` upload leases, a 30-day grace window, and monotonically incremented `PhysicalKey(locator, g+1)` on resurrection.

Git's mature object-store maintenance design validates the exact hazards Track B guards against:

- **[`git-gc`](https://git-scm.com/docs/git-gc)**: Never deletes newly created unreferenced loose objects immediately; instead, it enforces a configurable expiry grace period (`gc.pruneExpire`, default 2 weeks) so concurrent writers assembling commits or packs cannot have their in-flight objects deleted before the referencing tip updates.
- **[`git-multi-pack-index`](https://git-scm.com/docs/git-multi-pack-index)**: Indexes objects across multiple immutable packfiles with optional reachability bitmaps, avoiding full-store rewrites on every GC cycle while keeping lookups $O(\log N)$ across generations.

For ID's multi-tenant blob partitions, pairing `ReferenceIntent` TTL leases (for in-flight uploads) with generational `PhysicalKey(locator, g+1)` (for safe delayed deletion without S3 conditional-delete races) gives stronger safety than wall-clock-only prune grace windows.

## 3. Concrete ID Design Annotations (`B1`–`B3`)

- **B1 — Keep `redb` as Shape 1–2 default, but isolate hot write-heavy indexes behind `StorePort` for LSM/batched swap in Shape 3–4**: Because `SPO`/`POS`/`OSP` triples incur `3×` write amplification per assertion, Shapes 1–2 benefit from `redb`'s pure-Rust simplicity and zero C++ FFI, while Shapes 3–4 should batch `WriteTransaction`s and schedule off-peak `compact()` windows (or swap to an LSM/sharded backend behind `StorePort`).
- **B2 — Enforce hard `PhysicalKey(locator, g+1)` monotonicity before enabling `PHYSICAL_DELETION_ENABLED = true`**: Never reuse a tombstoned physical object key on re-upload; doing so eliminates delayed-delete resurrection races across S3, R2, B2, and local disk without requiring cloud-specific conditional delete semantics.
- **B3 — Never deduplicate plaintext hashes across tenant or jurisdiction boundaries**: Preserve Track B §4.4's three-tier split—plaintext BLAKE3 dedup locally and for explicit `AccessClass::Public` assets, and strictly per-`(tenant, jurisdiction)` keyed locators (`KDF(tenant_bucket_key, ContentId, g)`) on shared hubs to prevent Confirmation-of-a-File (COAF) oracles.

## 4. Verified Primary Sources

- `redb` Embedded Key-Value Store: <https://github.com/cberner/redb>
- Symas LMDB (Lightning Memory-Mapped Database): <https://www.symas.com/mdb>
- RocksDB Overview Wiki: <https://github.com/facebook/rocksdb/wiki/RocksDB-Overview>
- Git `git-gc` Documentation: <https://git-scm.com/docs/git-gc>
- Git `git-multi-pack-index` Documentation: <https://git-scm.com/docs/git-multi-pack-index>
