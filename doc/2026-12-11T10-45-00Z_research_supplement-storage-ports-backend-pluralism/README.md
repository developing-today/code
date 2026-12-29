# Supplement — Operator-Chosen Storage Ports and Non-Flattening Backend Pluralism

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track B record, §1.1–1.3 & §6.1–6.2 — [`doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md)
- **Cells covered:** `B16`–`B18` (batch `21513-b13`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track B §1.1 establishes ID's **non-flattening architectural invariant**: relational/graph indexes, append-only journals, ordered key-value tables, and content-addressed blobs MUST remain behind distinct store ports rather than being forced through one generic `put(k, v)` trait. Track B §6 adds that apps should express **semantic storage needs** (`id.storage-needs/v1`) while operators choose the concrete backend. Grounding both principles in the actual on-disk mechanics of SQLite, LMDB, `redb`, RocksDB, and `wasi-keyvalue` makes clear where portability succeeds and where leaky abstractions fail.

## 2. Backend engine mechanics and why flattening breaks them

### Copy-on-write B-trees: LMDB & `redb` (sources S2, S4)

- **Strengths:** Zero-copy memory-mapped reads (LMDB, source S4) or pure-Rust copy-on-write B-tree transactions (`redb`, source S2) deliver sub-microsecond point lookups, fast prefix range scans, and crash-safe MVCC snapshots with zero background compaction stalls.
- **Failure modes if misused:** Write amplification spikes on small random updates to large values; long-lived read transactions pin old pages and bloat file size; neither engine is designed to store multi-hundred-MB immutable media blobs inline.

### LSM-trees: RocksDB (source S3)

- **Strengths:** Converts random writes into sequential memtable flushes and sorted string tables (SSTs) with Bloom filters and pluggable compression — excelling at high-ingest append/event workloads and multi-TB datasets (source S3).
- **Failure modes if misused:** Background compaction causes tail-latency spikes and space amplification; point-read CPU cost rises across uncompacted levels; tuning write buffers, block caches, and compaction styles is operator-specific.

### Embedded relational B-tree: SQLite (source S1)

- **Strengths:** Single-file portable format (source S1) with secondary indexes, ad-hoc SQL joins, ACID transactions, and ubiquitous inspection tooling — ideal for local-first P2P laptops and single-node hubs.
- **Failure modes if misused:** Single-writer serialization under high concurrent write fan-in (mitigated partially by WAL + group commit, see `21513-b12`) and poor fit for multi-TB distributed object storage.

### Portable capability interface: `wasi-keyvalue` (source S5)

- **Lesson from WASI (source S5):** `wasi-keyvalue` deliberately splits `store` (point `get`/`set`/`delete`), `atomics` (CAS/increment), and `batch` into separate WIT interfaces so hosts without atomic CAS or range scans do not silently emulate them with racy read-modify-write loops. **Inference for ID:** `id.storage-needs/v1` should similarly declare capability-typed storage ports (`kv.point`, `kv.ordered_range`, `journal.append`, `blob.verified_stream`, `graph.indexed_query`) rather than one monolithic trait.

## 3. Operator-chosen mapping matrix (`id.storage-needs/v1`)

| Storage Port           | Local-First Laptop Default    | Heavy-Use Hub Default             | Why It Must Not Be Flattened                                              |
| ---------------------- | ----------------------------- | --------------------------------- | ------------------------------------------------------------------------- |
| `journal.append`       | SQLite WAL or `redb` (S1–S2)  | RocksDB / partitioned WAL (S3)    | Sequential append + prefix-chain integrity; zero random-in-place mutation |
| `graph.indexed_query`  | SQLite secondary indexes (S1) | PostgreSQL / dedicated index tier | Needs composite/covering indexes and cost-based query plans               |
| `kv.ordered_range`     | `redb` / LMDB (S2, S4)        | RocksDB prefix iterators (S3)     | Requires lexicographic range scans and snapshot isolation                 |
| `blob.verified_stream` | Content-addressed files + Bao | S3 / R2 object storage + CDN      | Streaming byte ranges and chunk proofs destroy B-tree page caches         |

## 4. Concrete Recommendations for ID

1. **Require explicit port declarations in `id.storage-needs/v1`:** Apps declare required ports (e.g., `blob.verified_stream`, `kv.ordered_range`) plus expected cardinality/durability hints (`ephemeral_cache` vs. `durable_journal`), never OS file paths or engine names.
2. **Enforce strict contract tests per store port:** Provide a shared conformance test suite for every port trait so operators swapping SQLite -> `redb` -> RocksDB verify identical ordering, crash-recovery, and isolation semantics.

## 5. Verified Primary Sources

- **S1:** SQLite Documentation, _Database File Format_ — <https://www.sqlite.org/fileformat2.html>
- **S2:** Christopher Berner, _redb: Embedded Key-Value Store in Pure Rust_ — <https://github.com/cberner/redb>
- **S3:** Meta / RocksDB, _RocksDB Overview (LSM-Tree Architecture)_ — <https://github.com/meta/rocksdb/wiki/RocksDB-Overview>
- **S4:** Symas Corporation, _Lightning Memory-Mapped Database (LMDB)_ — <https://www.symas.com/lmdb.php>
- **S5:** Bytecode Alliance / WASI, _wasi-keyvalue Proposal_ — <https://github.com/WebAssembly/wasi-keyvalue>
  | Storage Port | Local-First Laptop Default | Heavy-Use Hub Default | Why It Must Not Be Flattened |
  |---|---|---|---|
  | `journal.append` | SQLite WAL or `redb` (S1–S2) | RocksDB / partitioned WAL (S3) | Sequential append + prefix-chain integrity; zero random-in-place mutation |
  | `graph.indexed_query` | SQLite secondary indexes (S1) | PostgreSQL / dedicated index tier | Needs composite/covering indexes and cost-based query plans |
  | `kv.ordered_range` | `redb` / LMDB (S2, S4) | RocksDB prefix iterators (S3) | Requires lexicographic range scans and snapshot isolation |
  | `blob.verified_stream` | Content-addressed files + Bao | S3 / R2 object storage + CDN | Streaming byte ranges and chunk proofs destroy B-tree page caches |
- **S1:** SQLite Documentation, _Database File Format_ — <https://www.sqlite.org/fileformat2.html>
- **S2:** Christopher Berner, _redb: Embedded Key-Value Store in Pure Rust_ — <https://github.com/cberner/redb>
- **S3:** Meta / RocksDB, _RocksDB Overview (LSM-Tree Architecture)_ — <https://github.com/meta/rocksdb/wiki/RocksDB-Overview>
- **S4:** Symas Corporation, _Lightning Memory-Mapped Database (LMDB)_ — <https://www.symas.com/lmdb.php>
- **S5:** Bytecode Alliance / WASI, _wasi-keyvalue Proposal_ — <https://github.com/WebAssembly/wasi-keyvalue>
