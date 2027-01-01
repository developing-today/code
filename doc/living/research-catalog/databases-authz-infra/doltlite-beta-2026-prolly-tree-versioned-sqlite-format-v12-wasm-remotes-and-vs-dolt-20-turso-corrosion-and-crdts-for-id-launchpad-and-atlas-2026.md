# DoltLite Beta (2026): Content-Addressed Prolly-Tree Versioned SQLite (Format v12), BLAKE3 Chunk Store, WASM/OPFS, Decentralized Remotes, and Fit vs. Dolt 2.0, Turso, Corrosion, and CRDTs for `id`, `launchpad`, and `atlas`

- **Catalog Lane**: `doc/living/research-catalog/databases-authz-infra/`
- **Date**: `2026-12-31`
- **Status**: Living reference (`r2`, strictly additive)
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [`dolthub/doltlite` Repository (GitHub, Beta / Format v12)](https://github.com/dolthub/doltlite)
  - [`dolthub/doltlite` Releases (Nov–Dec 2026)](https://github.com/dolthub/doltlite/releases)
  - [`doltlite/doc/doltlite/storage-format.md` (Format Version 12, GitHub)](https://github.com/dolthub/doltlite/blob/master/doc/doltlite/storage-format.md)
  - [`doltlite/doc/doltlite/wasm.md` (`@dolthub/doltlite-wasm`, GitHub)](https://github.com/dolthub/doltlite/blob/master/doc/doltlite/wasm.md)
  - [`doltlite/performance-report.md` (Paired SQLite vs. DoltLite Benchmarks, Oct 22, 2026)](https://github.com/dolthub/doltlite/blob/master/performance-report.md)
  - [Introducing DoltLite — Tim Sehn (DoltHub Blog, Mar 25, 2026)](https://www.dolthub.com/blog/2026-03-25-doltlite/)
  - [Why DoltLite? — Tim Sehn (DoltHub Blog, Apr 27, 2026)](https://www.dolthub.com/blog/2026-04-27-why-doltlite/)
  - [How Fast Is DoltLite? — Tim Sehn (DoltHub Blog, Jun 8, 2026)](https://www.dolthub.com/blog/2026-06-08-how-fast-is-doltlite/)
  - [Dolt vs. DoltLite Storage Comparison (DoltHub Blog, Jul 8, 2026)](https://www.dolthub.com/blog/2026-07-08-dolt-doltlite-storage-comp/)
  - [DoltHub Now Supports DoltLite and Doltgres Databases (DoltHub Blog, Aug 7, 2026)](https://www.dolthub.com/blog/2026-08-07-dolthub-supports-doltlite-and-doltgres/)
  - [DoltLite on DoltHub (DoltHub Blog, Nov 2, 2026)](https://www.dolthub.com/blog/2026-11-02-doltlite-on-dolthub/)

---

## 1. Executive Summary

[`dolthub/doltlite`](https://github.com/dolthub/doltlite) (**DoltLite**) is an open-source (Apache 2.0 for DoltLite additions; Public Domain for upstream SQLite) embedded database that grafts a **content-addressed Prolly-tree chunk store** directly beneath SQLite's internal `btree.h` interface, leaving SQLite's parser, query planner, and VDBE bytecode engine upstream-derived ([`dolthub/doltlite`](https://github.com/dolthub/doltlite); [Dolt vs. DoltLite Storage Comparison](https://www.dolthub.com/blog/2026-07-08-dolt-doltlite-storage-comp/)). Launched in alpha on March 25, 2026 as an agentic-engineering ("Gas Town") experiment of ~18,000 lines of C ([Introducing DoltLite](https://www.dolthub.com/blog/2026-03-25-doltlite/)), DoltLite matured rapidly through 2026 into **Beta** with a **frozen on-disk Format Version 12**, full `file://`, `http://`, and **DoltHub** push/pull/clone/PR remotes, **BLAKE3** content addressing (accelerated on ARM64), automatic **JSON/JSONB key-level 3-way merging**, and a drop-in `@dolthub/doltlite-wasm` browser build backed by OPFS ([Releases](https://github.com/dolthub/doltlite/releases); [DoltLite on DoltHub](https://www.dolthub.com/blog/2026-11-02-doltlite-on-dolthub/); [`wasm.md`](https://github.com/dolthub/doltlite/blob/master/doc/doltlite/wasm.md)).

Crucially, DoltLite creates the first clean, apples-to-apples **B-tree vs. Prolly-tree performance bake-off** on an identical SQL engine: after mid-to-late-2026 optimization, DoltLite's paired CI medians against stock SQLite on file-backed workloads narrowed from an early `1.2x` read / `1.67x` batched-write / `4.0x` autocommit-write tax down to **`1.1x` on reads, `1.1x` on batched writes, and `2.8x` on single-row autocommit writes** ([How Fast Is DoltLite?](https://www.dolthub.com/blog/2026-06-08-how-fast-is-doltlite/); [`performance-report.md`](https://github.com/dolthub/doltlite/blob/master/performance-report.md)).

For `developing-today/code`, DoltLite represents a distinct decentralized/local-first design point from CRDTs (`cr-sqlite`/Corrosion, Automerge, Evolu): rather than silently converging concurrent edits via Last-Write-Wins (LWW), DoltLite surfaces structured **3-way cell/schema conflicts** with explicit commits, branches, merges, rebases, `dolt_blame_*`, and `dolt_diff_*` audit trails—making it an intriguing candidate for **offline-capable structured registries, agent scratchpads with instant rollback, and audit-grade metadata catalogs** in `id`, `launchpad`, and `atlas`, while keeping Turso/SQLite or Postgres/Spanner for high-concurrency multi-writer OLTP.

---

## 2. Architecture & Storage Internals (Format Version 12)

### 2.1 The `btree.h` Seam & Single-File Content-Addressed Chunk Store

Unlike [Dolt 2.0 and Doltgres 1.0](./dolt-20-and-doltgres-10-ga-prolly-tree-versioned-sql-archive-gc-and-decentralized-branch-merge-2026.md) (which are Go servers adapted from Noms and store a directory of table files, chunk journals, and zstd archives), DoltLite is a **C library** that preserves SQLite's single-file, embeddable model ([Dolt vs. DoltLite Storage Comparison](https://www.dolthub.com/blog/2026-07-08-dolt-doltlite-storage-comp/)):

- **Upstream SQLite compatibility**: Everything above `btree.h`—SQL parser, query optimizer, VDBE, virtual tables (FTS5, etc.), triggers, views, and generated columns—remains upstream SQLite (tracking SQLite `3.55.0` by Nov 2026, passing SQLite's 87,000+ acceptance tests; `DOLTLITE_PROLLY=0` compiles stock SQLite cleanly). By July 2026, DoltLite comprised ~50,000 lines of new C code with ~2,000 lines of upstream SQLite modifications ([Dolt vs. DoltLite Storage Comparison](https://www.dolthub.com/blog/2026-07-08-dolt-doltlite-storage-comp/)).
- **Prolly-tree splitter & BLAKE3 addressing**: DoltLite mirrors Dolt's `node_splitter.go` rolling-hash boundary function (**xxHash32 + Weibull distribution targeting 4 KB chunks**) so structural sharing and $O(\text{diff})$ comparisons remain history-independent. However, whereas Dolt hashes chunks with SHA-512 truncated to 20 bytes and compresses with Snappy/zstd, DoltLite uses **BLAKE3 truncated to 20 bytes** (with ARM64 acceleration added in late 2026) and stores chunks **uncompressed** inside a single file to match SQLite's simplicity and hex-editor debuggability ([Dolt vs. DoltLite Storage Comparison](https://www.dolthub.com/blog/2026-07-08-dolt-doltlite-storage-comp/); [Releases](https://github.com/dolthub/doltlite/releases)).
- **Frozen Format Version 12 (Beta)**: On-disk chunk-store **version 12** is frozen for Beta—every v12 file remains readable and writable by later v12 builds ([`storage-format.md`](https://github.com/dolthub/doltlite/blob/master/doc/doltlite/storage-format.md)). Durability uses append-only commit batches with sealed manifests rather than SQLite's page-level B-tree overwrites.
- **Garbage collection**: Unlike Dolt's online generational GC, DoltLite reclaims unreachable chunks via explicit `VACUUM` or `SELECT dolt_gc()`, performing a full rewrite while keeping concurrent readers live on pinned snapshots via POSIX file-descriptor semantics (plus dedicated recovery for interrupted Wasm GC and `VACUUM` on OPFS in late 2026) ([Dolt vs. DoltLite Storage Comparison](https://www.dolthub.com/blog/2026-07-08-dolt-doltlite-storage-comp/); [Releases](https://github.com/dolthub/doltlite/releases)).

### 2.2 Git-Style SQL Surface, Row-Level Staging & JSONB 3-Way Merging

DoltLite exposes its entire decentralized VCS through SQL scalar functions and virtual system tables ([`dolthub/doltlite`](https://github.com/dolthub/doltlite); [Releases](https://github.com/dolthub/doltlite/releases)):

- **Core VCS loop**: `dolt_config()`, `dolt_add()`, `dolt_commit()`, `dolt_branch()`, `dolt_checkout()`, `active_branch()`, `dolt_tag()`, `dolt_reset()`, `dolt_revert()`, `dolt_cherry_pick()`, `dolt_rebase()` (including interactive `-i` via an editable `dolt_rebase` plan table), `dolt_merge()`, `dolt_merge_bases()`, `dolt_hashof()`, `dolt_hashof_table()`, `dolt_hashof_db()`, and `dolt_gc()`.
- **Inspection & audit tables**: `dolt_status`, `dolt_log()`, `dolt_diff_<table>()`, `dolt_diff_stat()`, `dolt_patch()`, `dolt_history_<table>`, `dolt_at_<table>()`, `dolt_blame_<table>`, `dolt_schemas`, `dolt_ignore`, `dolt_docs`, and built-in data assertions via `dolt_tests` + `dolt_test_run()`.
- **Row-level staging (`dolt_workspace_<table>`)**: Allows partial commits at row granularity (`UPDATE dolt_workspace_ratings SET staged = 1 WHERE ...`), mirroring `git add -p` for tabular data.
- **Automatic JSON/JSONB key-level 3-way merge**: Added in late 2026, independent edits to distinct keys inside the same JSON or JSONB document (including nested objects) merge cleanly without triggering cell-level conflicts ([Releases](https://github.com/dolthub/doltlite/releases)).
- **Decentralized remotes**: Supports `file:///path/to/remote.doltlite`, self-hosted `http://` remotes, and **DoltHub** (`https://doltliteremoteapi.dolthub.com/<owner>/<db>`), with `dolt_creds_new()`, `dolt_remote()`, `dolt_push()`, `dolt_pull()`, `dolt_clone()`, lazy clones, and full DoltHub web workspaces + Pull Requests ([DoltLite on DoltHub](https://www.dolthub.com/blog/2026-11-02-doltlite-on-dolthub/)).

---

## 3. Benchmarks, Concurrency & Failure Modes

### 3.1 Verified Prolly-Tree vs. B-Tree Performance (Oct–Nov 2026)

In DoltLite's paired CI benchmark suite (`speedtest1`, 64 MiB caches on both engines, alternating execution order to control runner jitter) ([`performance-report.md`](https://github.com/dolthub/doltlite/blob/master/performance-report.md)):

| Workload                          | Stock SQLite (Median) | DoltLite (Median) | Ratio (DoltLite / SQLite) | Paired-Ratio Noise |
| --------------------------------- | --------------------- | ----------------- | ------------------------- | ------------------ |
| **File-backed Reads**             | `9.92s`               | `11.24s`          | **`1.1x`**                | `1.4%`             |
| **File-backed Batched Writes**    | `3.70s`               | `4.07s`           | **`1.1x`**                | `1.9%`             |
| **File-backed Autocommit Writes** | `901.36ms`            | `2.56s`           | **`2.8x`**                | `6.5%`             |
| **In-memory Reads**               | `9.09s`               | `10.98s`          | **`1.2x`**                | `1.3%`             |
| **In-memory Writes**              | `1.85s`               | `3.02s`           | **`1.6x`**                | `1.4%`             |

Additionally, the Nov 19, 2026 release optimized catalog serialization and branch/reset operations—cutting `dolt_reset('--hard')` on a 2,000-table database from **`19.19s` to `0.06s`**—and enforced a **`< 4 MB` CLI binary size ceiling** in PR CI ([Releases](https://github.com/dolthub/doltlite/releases)).

_Analytical note_: The `2.8x` single-row autocommit penalty is **structural**, not merely unoptimized code: every commit re-hashes modified Prolly-tree path nodes (BLAKE3) and seals an immutable chunk batch, whereas stock SQLite overwrites or WAL-appends fixed pages. Batching writes inside explicit transactions collapses that overhead to `~1.1x`.

### 3.2 Concurrency Contract & Failure Modes

DoltLite inherits SQLite's multi-process file-lock model with explicit branch semantics ([`dolthub/doltlite`](https://github.com/dolthub/doltlite)):

1. **Single durable writer (`SQLITE_BUSY`)**: Only one writer holds the exclusive file lock at a time; concurrent writers receive `SQLITE_BUSY` and must retry (no multi-writer MVCC like Turso's `BEGIN CONCURRENT`).
2. **Per-connection branch isolation**: Each connection selects its own branch, while the uncommitted working set belongs to the branch (visible to peer connections on the same branch). Commits, merges, and pushes re-confirm `HEAD` under lock so a stale tip never clobbers a peer.
3. **Non-durable merge conflicts**: Conflicts live strictly inside the active transaction (`BEGIN; SELECT dolt_merge('feature'); ... SELECT dolt_conflicts_resolve(...); SELECT dolt_commit('-Am', ...);`). Rolling back or disconnecting discards unresolved conflict state rather than leaving dirty conflict markers on disk.
4. **Uncompressed chunk-store growth & GC**: Because chunks are uncompressed and immutable, write-heavy workloads without periodic `dolt_gc()` / `VACUUM` will grow faster on disk than stock SQLite or zstd-archived Dolt 2.0.
5. **Lazy-clone GC hazard**: If an origin remote runs `dolt_gc()` and purges chunks that a lazy clone has not yet fetched, subsequent lazy reads fail (improved diagnostics added in late 2026) ([Releases](https://github.com/dolthub/doltlite/releases)).
6. **Beta & agentic-engineering provenance caveat**: While DoltLite is backed by 87,000+ SQLite tests, Valgrind, nightly fuzzing, and static analysis, it is still **Beta** (not GA) and originated as agent-generated C code—so any production adoption in `developing-today/code` should be gated behind format-v12 backup exports and explicit soak tests.

---

## 4. Cross-Platform, WASM & Android/Mobile Implications

- **Browser WASM (`@dolthub/doltlite-wasm`)**: Compiles SQLite's own `ext/wasm` target directly against the DoltLite C engine, keeping the `sqlite.org/wasm` JavaScript API unchanged while persisting the single-file chunk store on **OPFS** (with late-2026 crash recovery for interrupted Wasm GC and `VACUUM`) ([`wasm.md`](https://github.com/dolthub/doltlite/blob/master/doc/doltlite/wasm.md); [Why DoltLite?](https://www.dolthub.com/blog/2026-04-27-why-doltlite/); [Releases](https://github.com/dolthub/doltlite/releases)). Like stock SQLite WASM / Turso WASM, OPFS synchronous access handles require `COOP`/`COEP` headers for `SharedArrayBuffer` worker setups and careful single-writer tab coordination.
- **Rust, Android, iOS & CLI Embedding**: Because DoltLite is pure C (`libsqlite3`-compatible ABI seam, `< 4 MB` CLI binary), it links cleanly via C FFI into Rust (`id` / `launchpad` native binaries), Android NDK/JNI, iOS, Python, Go, and Node without requiring a Go runtime or external daemon.

---

## 5. Comparative Matrix: DoltLite Beta vs. Adjacent Local-First & Versioned Databases

| Dimension                 | **DoltLite Beta (Format v12)**                            | **Dolt 2.0 / Doltgres 1.0**                          | **Turso DB (`v0.8`) + Sync**                                  | **Fly Corrosion (`v1.0` / `cr-sqlite`)**      | **Evolu / PowerSync / Zero**                                   | **Cloudflare D1**                           |
| ------------------------- | --------------------------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------- | --------------------------------------------- | -------------------------------------------------------------- | ------------------------------------------- |
| **Core Model**            | Embedded SQLite + Prolly-tree chunk store (Git VCS)       | Server MySQL / Postgres + Noms Prolly-tree (Git VCS) | Rust SQLite rewrite (MVCC + `BEGIN CONCURRENT`) + logical CDC | Gossip SQLite (`cr-sqlite` CRDTs + SWIM/QUIC) | Local-first SQLite/IDB + E2EE or server-auth sync              | Managed edge SQLite (Durable Object backed) |
| **Conflict Model**        | Explicit 3-way merge, JSONB key merge, `dolt_conflicts_*` | Explicit 3-way merge + server PRs                    | Last-push-wins (Turso Sync)                                   | Automatic CRDT convergence (HLC LWW)          | CRDT (Evolu) or server-authoritative mutators (Zero/PowerSync) | Single primary writer + read replicas       |
| **Content Hash / Format** | BLAKE3-160, uncompressed single file (Format v12)         | SHA-512-160, Snappy/zstd directory store             | SQLite page format + MVStore                                  | SQLite pages + `__crsql_clock` tables         | SQLite / OPFS                                                  | Proprietary DO SQLite storage               |
| **Write Concurrency**     | Single writer (`SQLITE_BUSY`); branch per conn            | Multi-connection server                              | Concurrent writers (`BEGIN CONCURRENT`)                       | Local writes on every node, async gossip      | Local single-tab/device + async sync                           | Serialized per-DB primary                   |
| **WASM / Android**        | `@dolthub/doltlite-wasm` (OPFS) + C NDK                   | Server only (no WASM/mobile embed)                   | `@tursodatabase/database-wasm` + Rust/mobile                  | Rust daemon (cluster/edge nodes)              | First-class browser + mobile SDKs                              | Remote HTTP/Worker binding only             |
| **License & Maturity**    | Apache 2.0 + Public Domain; **Beta**                      | Apache 2.0; **GA**                                   | MIT engine (closed cloud; Supabase acq. Oct 2026)             | Apache 2.0; **v1.0 GA**                       | MIT / FSL / Apache 2.0                                         | Proprietary SaaS                            |

See sibling catalog articles for deep dives on each counterpart:

- [Dolt 2.0 & Doltgres 1.0 GA](./dolt-20-and-doltgres-10-ga-prolly-tree-versioned-sql-archive-gc-and-decentralized-branch-merge-2026.md)
- [Turso Database `v0.8` (Rust SQLite, MVCC, DBSP & Encryption)](./turso-database-v08-rust-sqlite-postgres-mvcc-group-commit-dbsp-and-encryption-2026.md)
- [Turso Sync 2026 vs. PowerSync, Zero & Evolu](./turso-sync-2026-logical-cdc-push-pull-partial-sync-last-push-wins-cve-2026-85698-and-vs-embedded-replicas-powersync-zero-and-evolu-for-id-launchpad-and-fleet-2026.md)
- [Litestream `0.5` & Supabase–Turso Acquisition vs. Cloudflare D1](./litestream-05-ltx-vfs-read-replicas-and-supabase-turso-acquisition-vs-cloudflare-d1-for-id-launchpad-and-fleet-2026.md)
- [Fly Corrosion `v1.0` (Gossip SQLite + `cr-sqlite` CRDTs)](./fly-corrosion-v100-2025-2026-gossip-sqlite-cr-sqlite-crdts-foca-swim-quinn-quic-pgwire-and-antithesis-dst-for-fleet-and-id-2026.md)
- [Evolu vs. Triplit (E2EE Relays & Local-First SQLite)](./evolu-vs-triplit-post-quantum-symmetric-e2ee-relays-range-reconciliation-and-local-first-sqlite-2026.md)
- [PowerSync 2025–2026 (SQLite Sync Streams & OPFS)](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md)
- [PGlite `0.4`–`0.5.15` (WASM PostgreSQL + OPFS)](./pglite-04-to-0515-2026-wasm-postgresql-186-pgvector-postgis-opfs-databricks-stewardship-and-vs-sqlite-turso-powersync-and-zero-for-id-and-launchpad-2026.md)

---

## 6. Concrete Relevance & Recommendations for `developing-today/code`

1. **Use DoltLite where _explicit disagreement and rollback_ beat silent CRDT convergence (`atlas` & agent sandboxes)**:
   - For `atlas` knowledge catalogs, configuration registries, or coding-agent scratch databases (where an agent proposes schema/data edits on a branch, runs `dolt_test_run()`, and a human reviews `dolt_diff_*` before merging to `main`), DoltLite provides native Git-for-SQLite semantics in a single `< 4 MB` embeddable C engine with zero server daemon overhead.
2. **Do NOT replace `id`'s Iroh/CRDT real-time sync or `fleet`'s multi-writer OLTP with DoltLite**:
   - Real-time collaborative editing in `id` requires frictionless, conflict-free convergence (CRDTs/Automerge/Iroh/Willow), whereas DoltLite's single-writer `SQLITE_BUSY` lock and explicit merge transactions fit coarse-grained branch/PR workflows rather than sub-second multi-user co-editing.
3. **Evaluate self-hosted `http://` or R2-backed static DoltLite remotes before depending on DoltHub**:
   - Because DoltLite supports `file://` and `http://` remotes natively, we can test serving read/push remotes from our own Cloudflare R2 / homelab HTTP endpoint without SaaS lock-in, while watching upstream Beta stability toward `1.0`.
4. **Always batch writes & schedule `dolt_gc()`**:
   - Wrap multi-row mutations in explicit `BEGIN ... COMMIT` transactions to stay near the `1.1x` batched-write floor (avoiding the `2.8x` autocommit Prolly-tree tax), and run periodic `SELECT dolt_gc();` on long-lived local databases to bound uncompressed chunk-store growth.

---

## 7. Implementation Checklist & Proposed Follow-Up Issue Spec

- [ ] **Benchmark DoltLite Beta (Format v12) via C FFI in a Rust spike** against stock SQLite / Turso `v0.8` on a representative `atlas` metadata catalog (10k–100k rows, branch/diff/merge + JSONB 3-way merge + `dolt_gc()` disk footprint).
- [ ] **Test `@dolthub/doltlite-wasm` + OPFS** in a `launchpad` browser prototype to verify `COOP`/`COEP` compatibility and interrupted-GC recovery behavior.
- [ ] **Verify self-hosted HTTP remote protocol** (`dolt_push` / `dolt_pull` / `dolt_clone`) against a minimal homelab/R2-backed server and confirm behavior when origin runs `dolt_gc()` during a lazy clone.

### Proposed GitHub Issue Spec (Ready to File)

- **Title**: `research(atlas/launchpad): evaluate DoltLite Beta (Format v12) for agent-branched local SQLite catalogs & WASM OPFS`
- **Labels**: `research-catalog`, `databases`, `enhancement`
- **Body Summary**: Prototype embedding `dolthub/doltlite` (Beta, Format v12) in a small Rust FFI + `@dolthub/doltlite-wasm` spike to benchmark batched writes (`~1.1x` target), JSONB 3-way merge, `dolt_test_run()` assertions, `dolt_gc()` disk overhead, and self-hosted `http://` remote push/pull for `atlas` and `launchpad` agent workflows (`Refs #20785`).
