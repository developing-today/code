# `mere-lsm-tree` / `mere-fjall`, Upstream `fjall` 3.1.13, and `daft-lance` / Arrow C ABI Extensions for `id`, `atlas`, and `fleet` (2026)

- **Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`#20785`)
- **Batch:** `research-library-lane4-b231-v1`
- **Snapshot date:** 2027-01-01
- **Scope:** Embedded Rust LSM-tree durability and bounded-read forks ([`mere-lsm-tree`](https://lib.rs/crates/mere-lsm-tree), [`mere-fjall`](https://lib.rs/crates/mere-fjall)) vs. upstream [`fjall` 3.0 → 3.1.13](https://fjall-rs.github.io/post/fjall-3/), plus the [Daft community extension split](https://www.eventual.ai/blog/daft-extensions-ecosystem) (`daft-lance` Python UDF packaging vs. native Arrow C Data Interface `cdylib` extensions).

## 1. Bounded-Read Rust LSM Forks vs. Upstream `fjall` 3.1.13

| Crate / Repo                                                                                                | Version / Date Verified                                                                                               | Upstream Base     | Key Differentiation                                                                                                                             | License           |
| ----------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | ----------------- |
| [`mere-lsm-tree`](https://lib.rs/crates/mere-lsm-tree) (`merely-made` / Eidetic)                            | `2.10.4` (Nov 3, 2026)                                                                                                | `lsm-tree 2.10.4` | Retains `lsm_tree` crate name; adds **bounded reads** for `mere-fjall` and `Muniment` (no WAL included)                                         | MIT OR Apache-2.0 |
| [`mere-fjall`](https://lib.rs/crates/mere-fjall) (`merely-made` / Eidetic)                                  | Fork of `fjall 2.11.2`                                                                                                | `fjall 2.11.2`    | Retains `fjall` library name; adds **bounded reads**, **bounded recovery**, and **owner-lifetime repairs** for `Muniment`                       | MIT OR Apache-2.0 |
| [`fjall-rs/fjall`](https://github.com/fjall-rs/fjall) ([v3 post](https://fjall-rs.github.io/post/fjall-3/)) | `3.0` (Sep 15, 2026) → `3.1.13` (Oct 25, 2026; [XERJ summary](https://xerj.org/rust/fjall-rust-lsm-key-value-engine)) | Upstream          | Skipped deserialization, 128-bit `xxh3` checksums, blob FD caching, exclusive file lock, O(1) range deletions, `Database`/`Keyspace` API rename | MIT OR Apache-2.0 |
| [`fjall-rs/lsm-tree`](https://github.com/fjall-rs/lsm-tree)                                                 | Active `3.x` lineage                                                                                                  | Upstream          | Partitioned indexes/filters, optional block hash indexes, per-level filter/index pinning, compaction filters, key-value separation              | MIT OR Apache-2.0 |

### Why the `mere-*` Fork Matters

- Both `mere-lsm-tree` and `mere-fjall` exist inside the **Eidetic** repository to harden embedded LSM storage for **Muniment**: capping read amplification/memory (`bounded reads`), bounding crash-recovery work (`bounded recovery`), and fixing owner-lifetime invariants (`owner-lifetime repairs`) without changing downstream `lsm_tree` / `fjall` imports.
- **Migration tension:** Because the `mere-*` forks are pinned to the **2.x** disk format (`lsm-tree 2.10.4` / `fjall 2.11.2`), they do not automatically inherit upstream **`fjall 3.x`** features — and upstream explicitly notes major version bumps require explicit migration paths.

### What Upstream `fjall 3.0 → 3.1.13` Added

- **Uncached read speedups & integrity:** Skips block deserialization (`2x–100x` faster uncached block reads per upstream release post, depending on block size and item count) and adds **128-bit `xxh3` checksums** by default on block and blob reads.
- **File descriptor & memory efficiency:** Caches blob file descriptors in a global `DescriptorTable` (`~15%` benchmark reduction noted by upstream) alongside partitioned block indexes/filters (`4K` paging on cache miss).
- **Safety & concurrency:** Replaces `Partition`/`Keyspace` with `Keyspace`/`Database` (`SingleWriterTxDatabase` and `OptimisticTxDatabase`), adds **exclusive Rust file locking** to reject unsupported multi-process opens, switches away from `miniz_oxide` toward `zlib-rs`, and adds **O(1) range deletions** (`[min, max]`) — which upstream flags as the hardest read-path feature to get right.
- **Design choice for `id` / `fleet`:** Use **upstream `fjall 3.1.13+`** for new local embedded KV stores that need corruption checksumming, multi-process lock protection, and range deletions; track `mere-fjall`'s bounded-recovery patches only if we enforce hard tail-latency/recovery budgets on constrained devices (or evaluate whether `3.x` can adopt similar bounded-read guards).

## 2. Daft Community Extensions: `daft-lance` & Native Arrow C ABI (`daft-ext`)

In late 2026, [`Eventual-Inc/Daft` releases](https://github.com/Eventual-Inc/Daft/releases) (Nov 3, 2026) removed the deprecated built-in `daft.io.lance` module and pointed users to the standalone **`daft-lance`** package. This completes the transition formalized in Eventual's [May 4, 2026 extensions ecosystem post](https://www.eventual.ai/blog/daft-extensions-ecosystem) (discussion `#6852`):

- **Path 1 — Python UDF extensions (`daft-lance`):** Packages `@daft.func` / `@daft.cls` decorators behind clean Python APIs for Lance-specific distributed operations such as compaction and indexing. Fast to iterate, but runs through Python UDF dispatch.
- **Path 2 — Native ABI extensions (`daft-ext`):** Uses plain C structs (**`ArrowSchema`** and **`ArrowArray`** from the Arrow C Data Interface) so extensions are decoupled from the host's `arrow-rs` version (`arrow-56`, `arrow-57`, or `arrow-58` feature flags in `daft-ext`).
  - Rust authors implement `DaftScalarFunction` (`name()`, `return_field()`, `call()`), register in `install()` via `#[daft_extension]`, compile a `cdylib` with `setuptools-rust` (`Binding::NoBinding`, **no PyO3 required**), and load via `daft.load_extension()` (or `sess.load_extension()` for test isolation).
  - **Vendor benchmark context:** Eventual cites `daft-h3` (native Rust H3 geospatial indexing) as **`3–16x` faster** than wrapping `h3-py` in a batch UDF — illustrating why moving hot lakehouse transforms from Python UDFs to the stable Arrow C ABI pays off.
- **Caveat:** `daft-lance` validates certain arguments against a fixed set (visible in [`daft/dataframe/dataframe.py`](https://github.com/Eventual-Inc/Daft/blob/main/daft/dataframe/dataframe.py)), so pinning matching `daft` + `daft-lance` versions in Nix/uv locks avoids runtime schema/option drift.

## Related Lane 4 Research

- [Eventual Daft 0.5 to 0.8-rc (2025–2026): Flotilla, Swordfish, Lance Split, and Iceberg](./eventual-daft-05-to-08rc-2025-2026-flotilla-ray-engine-swordfish-streaming-backpressure-lance-split-iceberg-and-vs-smallpond-3fs-for-fleet-and-atlas-2026.md)
- [LanceDB and Lance 2.3 (2025–2026): Planar Layout, Bitpacking, and R2/GCS Lakehouse](./lancedb-and-lance-23-2025-2026-planar-layout-bitpacking-lancedb-c-namespace-and-r2-gcs-lakehouse-vs-qdrant-slatedb-and-ducklake-2026.md)
- [SlateDB 0.12 to 0.18.1 (2026): Object-Storage LSM-Tree and R2 Economics](./slatedb-012-to-0181-2026-object-storage-lsm-tree-writer-fencing-distributed-compaction-mirror-and-r2-economics-for-fleet-and-id-2026.md)
- [Kùzu Archival, LadybugDB vs. HelixDB and SlateDB Embedded Graph](./kuzu-archival-ladybugdb-vs-helixdb-slatedb-embedded-graph-2026.md)
- [FoundationDB 7.3 to 8.0 (2025–2026): Deterministic Simulation and Sharded RocksDB](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md)

## Proposed Follow-Up Issues (`Refs #20785`)

- Benchmark `fjall 3.1.13` (`xxh3` checksums + exclusive lock + `OptimisticTxDatabase`) against `mere-fjall` (bounded reads/recovery) on a representative `id`/`fleet` local KV workload, tracking disk-format migration requirements.
- Pin `daft` + `daft-lance` together in `atlas`/`fleet` Python locks and evaluate authoring any custom Rust transforms as `daft-ext` Arrow C ABI `cdylib`s (no PyO3) rather than Python batch UDFs.

## Sources

- Lib.rs — [`mere-lsm-tree` 2.10.4](https://lib.rs/crates/mere-lsm-tree) and [`mere-fjall`](https://lib.rs/crates/mere-fjall)
- GitHub — [`fjall-rs/fjall`](https://github.com/fjall-rs/fjall) and [`fjall-rs/lsm-tree`](https://github.com/fjall-rs/lsm-tree)
- fjall-rs Blog — [Releasing Fjall 3.0](https://fjall-rs.github.io/post/fjall-3/) (2026-09-15)
- XERJ — [`fjall 3.1.13` summary](https://xerj.org/rust/fjall-rust-lsm-key-value-engine) (2026-12-26)
- GitHub — [`Eventual-Inc/Daft` Releases](https://github.com/Eventual-Inc/Daft/releases) (Nov 3, 2026)
- Eventual Blog — [Daft Extensions Featuring `daft-h3`](https://www.eventual.ai/blog/daft-extensions-ecosystem) (2026-05-04)
- Daft Docs — [I/O API (`daft[lance]`)](https://docs.daft.ai/en/stable/api/io/)
