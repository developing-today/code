# Research Supplement: Venti Archival Storage (FAST 2002)

- **Batch**: `21513-b360` (`code-producer-seat`)
- **Track / Cells**: Track A (`A478`-`A480`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: S. Quinlan and S. Dorward, _Venti: A New Approach to Archival Storage_, USENIX FAST 2002 -- https://www.usenix.org/conference/fast-02/venti-new-approach-archival-storage

## 1. Content-Addressed Write-Once Block Storage (A478)

Bell Labs' **Venti** (Plan 9) is a foundational **content-addressed, write-once** archival block storage server that replaces mutable block addresses with the cryptographic hash of each block's contents:

- **Block Identification (`score`)**: Each variable-size block (up to 56 KB) is addressed exclusively by its **SHA-1 hash** (called a `score`), along with a small `type` tag (distinguishing data blocks from pointer blocks).
- **Immutability & Write-Once Semantics**: Blocks stored in Venti can **never be overwritten or deleted**. Immutability eliminates complex distributed garbage collection, guarantees snapshot integrity (a single root `score` transitively authenticates an entire Merkle tree of files/snapshots), and makes caching trivial because a `(score, type)` mapping never goes stale.
- **Automatic Deduplication**: Writing an identical block twice produces the same `score`, so Venti coalesces duplicate blocks automatically across files, users, and daily snapshots without client-side coordination.

## 2. On-Disk Layout: Append-Only Arenas and Disk Index (A479)

To sustain high write throughput while supporting random reads by hash, Venti separates durable block storage from the lookup index:

- **Arenas (Append-Only Data Log)**: Blocks are compressed and appended sequentially into large fixed-size **arenas** (e.g., 500 MB each) stored across disk arrays. Each arena is self-describing (containing a directory of block headers/scores at the end of the arena), enabling complete index reconstruction from arenas alone if the index is lost.
- **Disk Index & Bloom/Cache Acceleration**: A hash-partitioned on-disk **index** maps `score -> (arena, offset, length, type)`. Because random SHA-1 lookups defeat spatial locality, Venti uses an in-memory block cache, an index cache, and write-coalescing/sealing so index updates remain bounded.
- **Tree-Structured Snapshots (e.g., `vac` and `fossil`)**: Higher-level file systems (`fossil` active FS + `vac` archival trees) build Merkle trees of pointer blocks above Venti, archiving full filesystem snapshots by flushing only newly modified blocks and recording the single root `score`.

## 3. Spec-Gen Invariants and Test Targets (A480)

- **Self-Verifying Reads**: On every read of `score`, Venti (or the client) can recompute `SHA-1(data)` and verify equality with `score`, detecting silent disk bit-rot or corrupted transfers immediately.
- **Content-Addressed Storage Test Targets**:
  1. Verify writing identical payload bytes twice returns the exact same `score` and increases arena storage consumption only once (idempotent deduplication).
  2. Verify reading a `score` whose underlying arena bytes were corrupted fails integrity verification (`hash(read_bytes) != score`).
  3. Verify sealing an arena writes a self-describing arena directory from which the `score -> location` index can be rebuilt identically after index wipe.
  4. Verify a Merkle snapshot tree shares unchanged child pointer blocks across two consecutive snapshots while producing distinct root `score`s when a single leaf changes.
- **Primary Source**: S. Quinlan and S. Dorward, _Venti: A New Approach to Archival Storage_, USENIX FAST 2002 -- https://www.usenix.org/conference/fast-02/venti-new-approach-archival-storage
