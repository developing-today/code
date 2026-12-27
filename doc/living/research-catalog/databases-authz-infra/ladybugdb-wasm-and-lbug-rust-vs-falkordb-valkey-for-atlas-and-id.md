# LadybugDB (Wasm / `lbug` Rust) vs. FalkorDB 6.4 (Valkey) for Atlas & id

- **Slug**: `ladybugdb-wasm-and-lbug-rust-vs-falkordb-valkey-for-atlas-and-id`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b053`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [LadybugDB (KuzuDB Successor) and FalkorDB 6.2–6.4 (Rust/Valkey GraphBLAS) in 2026](./ladybugdb-kuzu-successor-and-falkordb-62-rust-valkey-graph-2026.md)
- **Related Articles**:
  - [Kuzu Archival: LadybugDB vs. HelixDB & SlateDB Embedded Graph (2026)](./kuzu-archival-ladybugdb-vs-helixdb-slatedb-embedded-graph-2026.md)
  - [Oxigraph Wasm & RDF 1.2 vs. SurrealDB & Spanner Graph for Atlas](./oxigraph-wasm-and-rdf-12-vs-surrealdb-and-spanner-graph-for-atlas-starter.md)
  - [Valkey 9.2 Forkless Cache & Streams vs. NATS JetStream & rqlite](./valkey-92-forkless-cache-and-streams-vs-nats-jetstream-and-rqlite-for-id-fleet-and-super-2026.md)

## Executive Summary

**LadybugDB** (the MIT-licensed C++ successor to KuzuDB, exposed in Rust via `lbug` and in browsers via `@ladybugdb/wasm-core`) and **FalkorDB** (the Rust-rewritten GraphBLAS property-graph module `libfalkordb.{so,dylib}` loaded into **Valkey 9.2+**) are complementary rather than mutually exclusive graph tiers for **id** and **Atlas**. LadybugDB excels as a zero-daemon, local-first analytical and GraphRAG store with columnar compressed sparse row (CSR) storage, native vector/FTS indexing, optional Adaptive Radix Tree (ART) primary indexes, and browser Wasm execution. FalkorDB excels as a shared, low-latency, multi-tenant in-memory graph server riding inside an existing Valkey deployment—at the cost of RAM-bound graph capacity and **AGPLv3 / SSPLv1** copyleft compliance boundaries for networked services.

## 1. Architecture, History & Evolution

### LadybugDB (KuzuDB Successor)

Following KuzuDB's archival, **LadybugDB** emerged as the primary community-maintained continuation of Kuzu's embeddable columnar property-graph architecture ([Ladybug Flying Solo, Jul 2026](https://blog.ladybugdb.com/post/ladybug-flying-solo/)). While inheriting Kuzu's Cypher query language, columnar disk-based storage, CSR adjacency-list join indices, vectorized/factorized query processor, and serializable ACID transactions ([`lbug` on crates.io](https://crates.io/crates/lbug)), LadybugDB addressed three structural Kuzu pain points in 2026:

1. **Optional Hash vs. ART Indexing**: Kuzu hard-wired hash indexes on primary keys to accelerate Accumulate-Semijoin-Probe (ASP) joins, causing severe space amplification and slow range scans. LadybugDB decoupled hash indexing over two release cycles, allowing workloads to disable default hash indexes and select **Adaptive Radix Tree (ART)** indexing instead, paired with `disk_size_info()` and `show_indexes()` introspection UDFs ([Ladybug Flying Solo](https://blog.ladybugdb.com/post/ladybug-flying-solo/)).
2. **In-Place Storage Format Evolution**: Kuzu broke on-disk compatibility every release, requiring full export/import cycles. LadybugDB introduced a Typespec-to-C++ code generator that persists record sizes on disk (analogous to lightweight Protobuf for WAL and storage records), enabling forward-compatible in-place upgrades when fields are added ([Ladybug Flying Solo](https://blog.ladybugdb.com/post/ladybug-flying-solo/)).
3. **Broad Packaging**: Official packaging expanded across 9+ languages, `crates.io` (`lbug`), `@ladybugdb/wasm-core`, Homebrew, Debian, RPM, FreeBSD, and Nix ([Ladybug Flying Solo](https://blog.ladybugdb.com/post/ladybug-flying-solo/)).

### FalkorDB (Rust `libfalkordb` on Valkey 9.2+)

**FalkorDB** (originally spun out from RedisGraph) transitioned its core implementation to **Rust**, compiling a native dynamic module (`libfalkordb.so` on Linux, `libfalkordb.dylib` on macOS) targeting **Valkey 9.2+** and Redis ([FalkorDB GitHub](https://github.com/falkordb/falkordb); [FalkorDB on Valkey](https://www.falkordb.com/valkey/)). Rather than pointer-chasing adjacency lists on disk, FalkorDB represents graph topology as **GraphBLAS sparse adjacency matrices** in memory and executes OpenCypher (`GRAPH.QUERY`) traversals as sparse matrix-matrix / matrix-vector linear algebra operations.

## 2. Mechanics, Protocols & State Models

| Dimension            | LadybugDB (`lbug` / `@ladybugdb/wasm-core`)                       | FalkorDB (`libfalkordb` on Valkey 9.2+)                          |
| :------------------- | :---------------------------------------------------------------- | :--------------------------------------------------------------- |
| **Execution Tier**   | In-process embedded library (native C++/Rust FFI or browser Wasm) | In-process Valkey server module (`--loadmodule libfalkordb.so`)  |
| **Storage Engine**   | Disk-backed columnar tables + CSR adjacency lists + WAL           | In-memory GraphBLAS sparse matrices + Valkey RDB/AOF persistence |
| **Query Language**   | Cypher + UDFs (`disk_size_info()`, `show_indexes()`)              | OpenCypher via RESP commands (`GRAPH.QUERY`)                     |
| **Hybrid Retrieval** | Native property graph + vector index + full-text search (FTS)     | Property graph + vector index + full-text search (GraphRAG)      |
| **Multi-Tenancy**    | File-per-workspace / per-user local DB files                      | Many isolated named graphs inside a single Valkey instance       |
| **Transactions**     | Serializable ACID transactions                                    | Valkey command-level execution with module thread-pool dispatch  |
| **License**          | **MIT** (permissive)                                              | Dual-licensed **AGPLv3** or **SSPLv1**                           |

### Indexing & Memory Trade-Offs

- **LadybugDB ART vs. Hash**: Hash indexes maximize point-probe throughput for ASP joins but inflate on-disk footprint and break key ordering. Switching to ART shrinks index overhead on string/composite keys and unlocks range queries; `CALL disk_size_info() RETURN *;` breaks down `category`, `name`, `num_pages`, and `size_bytes` per table and index so teams can audit amplification before shipping local caches ([Ladybug Flying Solo](https://blog.ladybugdb.com/post/ladybug-flying-solo/)).
- **FalkorDB + Valkey 9.2 Persistence**: FalkorDB inherits Valkey's replication and persistence hooks ([FalkorDB on Valkey](https://www.falkordb.com/valkey/)). Because Valkey 9.2 introduced forkless BGSAVE mechanisms for core dictionary types, loading a third-party C/Rust module with custom opaque GraphBLAS heap allocations requires validating whether `BGSAVE` falls back to `fork()` copy-on-write (CoW) memory spikes or supports Valkey's forkless snapshot path cleanly under write-heavy GraphRAG ingestion.

## 3. Benchmarks, Sizing & Performance Characteristics

- **LadybugDB Space Amplification Fix**: The LadybugDB authors report that importing a 1 GB Parquet dataset into legacy Kuzu consumed 10–20 GB on disk due to mandatory hash-index amplification, whereas LadybugDB demonstrates a billion-scale graph distributed as a 10 GB `zstd`-compressed database (20 GB decompressed on disk) queryable in under 8 GB of RAM ([Ladybug Flying Solo](https://blog.ladybugdb.com/post/ladybug-flying-solo/)).
- **Rust Crate Footprint**: On crates.io, `lbug` `v0.23.1` (published Nov 29, 2026) requires MSRV `1.81.0` and ships as a **9.73 MiB** crate (~539K SLoC including bundled C++ engine sources), meaning clean Cargo builds compile a substantial C++ tree unless prebuilt static archives are cached via Nix ([`lbug` crates.io](https://crates.io/crates/lbug)).
- **FalkorDB Latency Profile**: Because graphs reside entirely in Valkey RAM and traversals execute as SIMD/threaded GraphBLAS sparse matrix multiplications inside the same server process as cache keys, multi-hop neighborhood queries avoid network hops and disk seeks—at the cost of provisioning enough RAM for all active tenant graphs plus RDB/AOF headroom ([FalkorDB on Valkey](https://www.falkordb.com/valkey/)).

## 4. Cross-Platform, Wasm & Android Implications

### WebAssembly (`@ladybugdb/wasm-core`)

`LadybugDB/ladybug-wasm` publishes three distinct Wasm builds, each in **Async** (default, Web Worker / Node worker thread) and **Sync** (main-thread blocking, CLI/prototyping only) variants ([Ladybug-Wasm GitHub](https://github.com/LadybugDB/ladybug-wasm)):

1. **Default (Single-Threaded, Emscripten FS)**: Smallest bundle, works in browsers and Node.js without Cross-Origin Isolation (`COOP`/`COEP`) headers, but limited to single-core execution.
2. **Multi-Threaded (Emscripten FS)**: Larger bundle; requires `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp` in browsers for `SharedArrayBuffer`.
3. **Node.js (`NODEFS`, CommonJS, Multi-Threaded)**: Uses host filesystem directly; incompatible with browser runtimes.

**Critical Wasm Gotcha**: Objects cannot cross variant or async/sync boundaries (a `Database` created in Default cannot be passed to Multi-Threaded, nor Sync to Async), and bundlers like Vite/Webpack must copy the worker script into the output directory or override its path via `setWorkerPath` ([Ladybug-Wasm GitHub](https://github.com/LadybugDB/ladybug-wasm)).

### Nix & Android NDK Cross-Compilation

Because `lbug` wraps a ~539K SLoC C++ engine (`cmake` build), integrating it into a pure-Rust workspace introduces C++ toolchain coupling:

- **Linux `x86_64` & macOS `aarch64`**: Straightforward inside a Nix flake using `pkgs.cmake` + prebuilt/cached derivation outputs (upstream already maintains Nix packaging).
- **Android (`aarch64-linux-android`, NDK `r29`, 16 KB page alignment)**: Requires passing `-Wl,-z,max-page-size=16384` through CMake's `CMAKE_SHARED_LINKER_FLAGS` / `cc-rs` and verifying libc++ static vs. shared linkage so the resulting `.so` satisfies Google Play's 16 KB page-size mandate without ballooning APK size.
- **FalkorDB**: Strictly server-side (`x86_64`/`aarch64` Linux/macOS Valkey hosts); zero Wasm or Android client applicability.

## 5. Failure Modes & Operational Gotchas

1. **AGPLv3 / SSPLv1 Compliance Boundary (FalkorDB)**: FalkorDB is dual-licensed under **SSPLv1 or AGPLv3** ([FalkorDB GitHub](https://github.com/falkordb/falkordb)). Running an unmodified `libfalkordb.so` as a backend storage server behind an internal API generally avoids AGPL source-disclosure triggers for _unmodified_ binaries, but any patch to `libfalkordb` exposed over a network service triggers AGPLv3 source disclosure, and commercial multi-tenant DBaaS offerings must carefully audit SSPLv1/AGPLv3 obligations.
2. **Redis-to-Valkey Persistence Incompatibility**: FalkorDB explicitly warns that `./data` directories written by older Redis-based FalkorDB images cannot be reused directly by Valkey-based FalkorDB images without running the Redis-to-Valkey migration procedure ([FalkorDB GitHub](https://github.com/falkordb/falkordb)).
3. **Wasm Serialization Overhead & Main-Thread Stalls**: Using `@ladybugdb/wasm-core` Async mode protects UI responsiveness at the cost of structured-clone serialization across the Web Worker boundary; switching to Sync mode in a browser UI risks freezing the main thread on large Cypher traversals ([Ladybug-Wasm GitHub](https://github.com/LadybugDB/ladybug-wasm)).
4. **C++ Build Latency in Rust CI**: Rebuilding `lbug`'s bundled C++ core from source on every CI run slows Rust iteration unless `lbug` is isolated in a cached Nix derivation or feature-gated behind an optional workspace crate.

## 6. Epistemic Boundary: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `lbug` `v0.23.1` is published on crates.io under the MIT license with MSRV `1.81.0`, ~539K SLoC, and 9.73 MiB package size ([`lbug` crates.io](https://crates.io/crates/lbug)).
  - `@ladybugdb/wasm-core` ships Default, Multi-Threaded (requires COOP/COEP), and Node.js (`NODEFS`) builds in non-interchangeable Async and Sync variants ([Ladybug-Wasm GitHub](https://github.com/LadybugDB/ladybug-wasm)).
  - LadybugDB added optional ART indexing, `disk_size_info()`, `show_indexes()`, and Typespec-generated forward-compatible WAL/storage records ([Ladybug Flying Solo](https://blog.ladybugdb.com/post/ladybug-flying-solo/)).
  - FalkorDB's Rust module (`libfalkordb.{so,dylib}`) supports Valkey 9.2+, uses GraphBLAS sparse matrices, supports multi-tenant isolated graphs, and is dual-licensed under SSPLv1 or AGPLv3 ([FalkorDB GitHub](https://github.com/falkordb/falkordb); [FalkorDB on Valkey](https://www.falkordb.com/valkey/)).
- **Vendor / Author Claims**:
  - LadybugDB's claim of querying a 10 GB `zstd` (20 GB decompressed) billion-scale graph in <8 GB RAM and eliminating Kuzu's 10–20 GB per 1 GB Parquet amplification comes from the LadybugDB team's own July 2026 release post and has not been independently reproduced on our `id` dependency corpus.
  - FalkorDB's claim of "+0 added · 0 changed" operational overhead on existing Valkey clusters is vendor marketing and assumes GraphBLAS RAM budgets and snapshot behavior fit existing Valkey sizing.
- **Speculation / Open Validation**:
  - Whether `lbug` `v0.24.0` (referenced in upstream release notes and the parent deep-dive) has landed on crates.io beyond `v0.23.1` or requires git-pinned Nix builds.
  - Exact `disk_size_info()` ratio of ART vs. hash indexes on a 100k–1M edge `id` workspace graph, and whether Valkey 9.2.2 forkless BGSAVE avoids CoW spikes when `libfalkordb.so` holds multi-GB GraphBLAS matrices.

## 7. Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id` & `Atlas` (Local-First Knowledge & Dependency Graph)**: **Adopt LadybugDB (`lbug` / `@ladybugdb/wasm-core`) as the primary embedded graph tier.** Its MIT license, single-file columnar storage, ART indexing, and zero-COOP Default Wasm build allow `id` desktop/CLI and browser workspaces to query code, document, and entity graphs offline without running a daemon. Gate `lbug` behind a Nix-cached feature flag to keep Rust compile times fast.
- **`Super` & `Fleet` (Shared Multi-Tenant Server GraphRAG)**: **Evaluate FalkorDB on Valkey 9.2+ only when sub-10ms shared multi-tenant traversal is required and Valkey is already deployed.** Keep `libfalkordb.so` strictly unmodified behind internal `Fleet` service boundaries to maintain clean AGPLv3 compliance, and benchmark memory headroom + BGSAVE behavior before committing production graphs.
- **`Launchpad` & `Roc`**: `Launchpad` can ship `@ladybugdb/wasm-core` (Default Async worker build) for client-side dependency/graph inspection without requiring COOP/COEP headers on static pages; `Roc` game runtimes do not need a property-graph engine in the hot loop, though `ROC Arcade` catalog/metadata tooling can query exported LadybugDB snapshots offline.

## Primary Citations

1. [LadybugDB Blog — Ladybug Flying Solo (Jul 1, 2026)](https://blog.ladybugdb.com/post/ladybug-flying-solo/)
2. [LadybugDB/ladybug-wasm — Official WebAssembly Build & Variants (GitHub)](https://github.com/LadybugDB/ladybug-wasm)
3. [crates.io — `lbug` v0.23.1 Rust Crate Metadata (Nov 29, 2026)](https://crates.io/crates/lbug)
4. [FalkorDB/FalkorDB — Rust Valkey/Redis GraphBLAS Module & License (GitHub)](https://github.com/falkordb/falkordb)
5. [FalkorDB — Turn Valkey into a Graph Database (Valkey 9.2+)](https://www.falkordb.com/valkey/)
