---
slug: automerge-35-vs-loro-120-wasm-budget-for-id-web
title: "Benchmarking Automerge 3.5 vs. Loro 1.20 Rust/Wasm Footprint & History Compaction for id"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-03-28"
tracking: "Refs #20785"
related_items:
  - automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md
  - automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md
  - loro-crdt-and-diamond-types-late-2026-refresh.md
  - eg-walker-and-loro-15-moveable-tree-for-id-starter.md
  - keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md
---

# Benchmarking `Automerge 3.5` vs. `Loro 1.20` Rust/Wasm Footprint & History Compaction for `id`

- **Revision**: `r2` (promoted from `r1` starter draft)
- **Tracking**: `Refs #20785`
- **Related Research**:
  - [CRDT Engines in 2026: Automerge 3.0–3.5 vs. Loro 1.20 vs. Yjs 13.6](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
  - [Automerge Mid-2026 (Hexane v1, redb, Iroh v1.0 Subduction & BeeKEM) vs. Loro 1.20](./automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md)
  - [Eg-walker Event-Graph Replay vs. Loro v1.5+ Moveable Tree for id](./eg-walker-and-loro-15-moveable-tree-for-id-starter.md)

## 1. Executive Summary

Both **Automerge (`3.5` / Repo `3.0`)** and **Loro (`1.20`)** ship full-history, Rust-compiled Wasm CRDT engines whose gzipped browser payloads sit above **1 MB**—roughly **40x–53x** larger than pure-JS `Yjs 13.6` (`~29 KB` min+gz) ([PkgPulse 2026](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)). For **`id` Web**, that Wasm download cost is acceptable only when amortized behind code-split worker loading and paired with strict memory and history-compaction policies.

Between the two Rust+Wasm engines, their runtime memory and compaction strategies diverge sharply:

- **Automerge `3.x` + Repo `3.0` (Subduction / Sedimentrees)** eliminates historical RAM bloat by keeping documents in a **compressed columnar representation at runtime**—cutting a _Moby Dick_ paste from **700 MB** in Automerge 2 to **1.3 MB** in Automerge 3 and collapsing pathological multi-hour loads to **9 seconds** ([Automerge 3.0 Blog](https://automerge.org/blog/automerge-3/)). On disk and over the wire, `automerge-repo 3.0` compacts loose commits into **Sedimentree fragments** so sync servers can reconcile opaque/encrypted chunks without loading full documents into RAM ([Automerge Storage Docs](https://automerge.org/docs/reference/under-the-hood/storage/), [Automerge Concepts](https://automerge.org/docs/reference/concepts/)).
- **Loro `1.20`** separates a block-compressed `OpLog` from `DocState` using **Eg-walker** replay (lazy-loading history blocks on demand) and provides first-class **Shallow Snapshots** (`export({ mode: "shallow-snapshot", frontiers })`) that physically discard pre-frontier history for **70–90%** typical size reduction and permanent privacy redaction ([Loro 1.0 Blog](https://loro.dev/blog/v1.0), [Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).

## 2. Architecture & Storage Mechanics

### 2.1 Automerge `3.x`: Compressed Columnar Runtime & Sedimentrees

Automerge 1.x and 2.x stored history compactly on disk using a compressed columnar format, but expanded that metadata into uncompressed in-memory structures upon load—causing severe RAM inflation on large or long-lived documents ([Automerge 3.0 Blog](https://automerge.org/blog/automerge-3/)).

- **In-Memory Columnar Execution (`3.0+`)**: Automerge 3.0 re-architected the engine to operate directly on the compressed columnar representation in RAM, preserving full Git-like change DAG semantics (commit hashes, parent pointers, actor IDs, fork/merge/diff) while drastically shrinking heap usage ([Automerge 3.0 Blog](https://automerge.org/blog/automerge-3/)).
- **Sedimentree Compaction (`automerge-repo 3.0` / Subduction)**: Rather than discarding old history via hard truncation, Repo `3.0` stores documents as loose commits plus compacted **fragments** covering spans between a head commit and boundary commits inside pluggable key/value `StorageAdapter`s (IndexedDB in browsers, SQLite in Node/native) with compare-and-swap multi-tab concurrency ([Automerge Storage Docs](https://automerge.org/docs/reference/under-the-hood/storage/)).
- **Content-Opaque Relay Sync**: Because Sedimentree sync metadata is separated from encrypted commit blobs, relays and sync servers can reconcile differences without decrypting or hydrating the Automerge document in memory ([Automerge Concepts](https://automerge.org/docs/reference/concepts/)).

### 2.2 Loro `1.20`: Block `OpLog`, Eg-walker Lazy Load & Shallow Snapshots

Loro approaches the same full-history problem from the **Eg-walker** direction:

- **Block-Partitioned `OpLog` + `DocState`**: Loro stores document history and live state in individually compressed blocks, loading history blocks lazily only when time-travel or concurrent-branch replay requires them ([Loro 1.0 Blog](https://loro.dev/blog/v1.0)).
- **True History Truncation (`shallow-snapshot`)**: Unlike Sedimentree fragment compaction (which retains full causal history in compressed chunks), Loro's `shallow-snapshot` acts like `git clone --depth=1`, stripping operations prior to the chosen `frontiers` while preserving the exact live state. This simultaneously shrinks storage/transfer payloads and enables GDPR/PII redaction of deleted sensitive strings ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).

## 3. Wasm Budget & Performance Comparison

| Metric / Property                          | `Automerge 3.5.0` (Rust + Wasm)                                                   | `Loro 1.20.0` (Rust + Wasm)                                                   | `Yjs 13.6.33` (Baseline, Pure JS)                           |
| :----------------------------------------- | :-------------------------------------------------------------------------------- | :---------------------------------------------------------------------------- | :---------------------------------------------------------- |
| **Web Bundle (min+gz, PkgPulse Apr 2026)** | `~1.15 MB` Wasm                                                                   | `~1.54 MB` Wasm                                                               | `~29 KB` JS (no Wasm)                                       |
| **Runtime Memory Strategy**                | Compressed columnar runtime (`700 MB` -> `1.3 MB` on _Moby Dick_ vs. 2.x)         | Eg-walker ephemeral merge state + lazy-loaded compressed `OpLog` blocks       | Tombstone GC by default (drops history)                     |
| **Compaction / Pruning Model**             | Sedimentree commit-to-fragment compaction (retains full DAG)                      | `shallow-snapshot` frontier truncation (`70–90%` typical reduction)           | Automatic GC (no full history)                              |
| **Sync & Persistence Stack**               | Turnkey `@automerge/automerge-repo 3.0` + Subduction + optional Keyhive E2EE      | Bring-your-own storage/transport (`loro-websocket`, `loro-protocol`, or Iroh) | `y-websocket`, `y-indexeddb`, `y-webrtc`                    |
| **Text Merge Semantics**                   | RGA-derived sequence CRDT (`string` default in 3.0; `ImmutableString` for atomic) | **Fugue** maximal non-interleaving text + Rich Text + Moveable Tree           | `YATA`                                                      |
| **Editor Bindings Maturity**               | `@automerge/prosemirror` v0.3.0, `@automerge/automerge-codemirror` v0.4.0         | Pre-1.0 `loro-prosemirror`, `loro-codemirror`                                 | Production-mature (Tiptap, ProseMirror, CodeMirror, Monaco) |

## 4. Failure Modes & Compaction Governance Rules for `id`

### 4.1 Wasm Cold-Start & Browser Memory Traps

1. **Main-Thread Compilation Stall**: Downloading, compiling, and instantiating a `1.15–1.54 MB` gzipped Wasm module (`~3.5–5 MB` uncompressed) synchronously on the main thread degrades First Input Delay and INP on mid-range mobile browsers. **Rule**: Always load CRDT Wasm via `WebAssembly.instantiateStreaming` inside a dedicated Web Worker / SharedWorker, cached via Service Worker immutable asset hashing.
2. **Wasm Linear Memory High-Water Mark**: Browser Wasm linear memory grows monotonically and is rarely returned to the OS until the Worker terminates. Opening dozens of large documents sequentially in one long-lived Worker can trigger iOS Safari / Android Chrome tab kills even if live CRDT RAM is low. **Rule**: Enforce an LRU cap on open `DocHandle` / `LoroDoc` instances per Worker and recycle idle Workers when `wasm.memory.buffer.byteLength` exceeds a threshold (e.g., `256 MB` desktop / `96 MB` mobile).

### 4.2 Shallow-Snapshot Truncation Policy (Loro) vs. Fragment Policy (Automerge)

- **Loro Shallow-Snapshot Cutoff Rules**:
  1. **Never truncate unilaterally on an uncoordinated client**: Because peers with frontiers older than the shallow snapshot point cannot incrementally sync ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)), advance the active shallow frontier only after archiving the full `snapshot` to cold storage (`iroh-blobs` / R2) and recording a monotonic epoch watermark.
  2. **Trigger Thresholds**: Compact when `full_snapshot_bytes > 4x shallow_snapshot_bytes` or `full_snapshot_bytes > 8 MiB`, retaining a rolling grace window (e.g., 30 days of recent ops or last `N` checkpoints) so intermittently offline devices can still delta-sync cleanly.
  3. **Forced Redaction Path**: When a user explicitly purges sensitive data, immediately mint a new shallow snapshot at `doc.frontiers()`, rotate the document's Keyhive encryption epoch, and require all peers to re-bootstrap from the redacted snapshot.
- **Automerge Sedimentree Compaction Rules**:
  1. Rely on Repo `3.0`'s automatic loose-commit-to-fragment compaction in `IndexedDBStorageAdapter` / SQLite to keep load times bounded without breaking offline peer mergeability.
  2. When permanent deletion/redaction is required (GDPR/secret removal), Automerge's full-DAG model requires creating a fresh document ID from the redacted snapshot and tombstoning/unlinking the old URL, because Sedimentree compaction preserves historical commits.

## 5. Cross-Platform, Wasm & Android Implications

- **Desktop & CLI (`id` Native Rust)**: Zero Wasm download penalty; both `automerge` and `loro` run natively with direct mmap/SQLite/`redb` persistence.
- **Browser (`id` Web & `Launchpad`)**: `Automerge 3.5` saves roughly `~390 KB` min+gz over `Loro 1.20` (`~1.15 MB` vs. `~1.54 MB` in PkgPulse's build), and Automerge's "Automerge Anywhere" packaging targets bundler-free web, React Native, and Cloudflare Workers ([Automerge Blog](https://automerge.org/blog/)).
- **Android / iOS**: Native Rust bindings (UniFFI/JNI) eliminate Wasm linear-memory ceilings on mobile; however, mobile background sync windows are short, favoring Sedimentree fragment sync (Automerge) or shallow-snapshot bootstrap (Loro) over full-history replay.

## 6. Concrete Relevance to `developing-today/code`

- **`id` Web & Desktop**: Use a **split budget**—keep `Launchpad` and public read-only `id` pages completely Wasm-free (server-rendered or lightweight HTML), and lazy-load the CRDT Worker strictly for interactive collaborative sessions. Define a concrete **100k-edit `id` benchmark suite** measuring (a) Brotli/gzip Wasm size, (b) Worker cold-start time, (c) peak Wasm linear memory, and (d) 30-day offline merge time for both `Automerge 3.5` and `Loro 1.20`.
- **`Roc` (ROC Arcade)**: Game state sync does not belong in a `1.15–1.54 MB` document CRDT (use deterministic rollback / GGRS for gameplay); reserve Automerge/Loro strictly for collaborative editor tools (level manifests, dialogue graphs, asset catalogs).
- **`Launchpad`**: Enforce CI bundle-size gates (`< 100 KB` gzipped initial JS on landing routes) so CRDT Wasm modules can never accidentally enter the critical render path.
- **`Super`**: Share a single `StorageAdapter` / snapshot-archival abstraction across desktop and web shells so shallow-snapshot archives and Sedimentree fragments interoperate cleanly.
- **`Fleet`**: Host content-opaque sync relays (Subduction/Sedimentree or encrypted Loro snapshot pins) on `Fleet` nodes to keep server RAM flat regardless of client document history depth.

## 7. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**:
  - PkgPulse (Apr 12, 2026) measured min+gz web bundles at `~29 KB` (`Yjs 13.6.33`), `~1.15 MB` (`Automerge 3.5.0` Wasm), and `~1.54 MB` (`Loro 1.20.0` Wasm), with all three under the MIT license ([PkgPulse 2026](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)).
  - Automerge 3.0 switched runtime execution to its compressed columnar format and made collaborative `string` the default (`ImmutableString` for atomic strings) ([Automerge 3.0 Blog](https://automerge.org/blog/automerge-3/)).
  - `automerge-repo 3.0` (Dec 2026) runs on Subduction with Sedimentree commit/fragment storage, pluggable IndexedDB/SQLite adapters, and optional Keyhive E2EE ([This Month in Automerge Dec '26](https://automerge.org/blog/2026-december/), [Automerge Storage Docs](https://automerge.org/docs/reference/under-the-hood/storage/)).
  - Loro's `shallow-snapshot` mode trims history prior to specified `frontiers`, preventing incremental sync with peers behind that frontier ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).
- **Vendor / Author Claims**:
  - Automerge's 3.0 announcement reports _Moby Dick_ memory dropping from **700 MB -> 1.3 MB** and an extreme load dropping from **17 hours -> 9 seconds** (summarized in later ecosystem guides as "up to 100x lower memory") ([Automerge 3.0 Blog](https://automerge.org/blog/automerge-3/)).
  - Loro reports **70–90%** typical snapshot size reduction with `shallow-snapshot` and **30x–37x** parse speedups on its 1.66M-op v1.0 benchmark ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots), [Loro 1.0 Blog](https://loro.dev/blog/v1.0)).
- **Speculation / Open Engineering Work**:
  - Exact `id`-specific RAM, IndexedDB quota consumption, and Brotli-compressed Wasm sizes (with `wasm-opt -Oz` and stripped debug info) remain to be benchmarked in `developing-today/code` CI against real `id` workspace fixtures.

## 8. Primary Citations

1. [Automerge 3.0 Announcement — Compressed Columnar Runtime & Memory Reduction (Jul 2025)](https://automerge.org/blog/automerge-3/)
2. [This Month in Automerge: December '26 — Automerge Repo 3.0, Subduction & Keyhive (Dec 9, 2026)](https://automerge.org/blog/2026-december/)
3. [Automerge Reference — Under the Hood: Storage & Sedimentrees](https://automerge.org/docs/reference/under-the-hood/storage/)
4. [Automerge Reference — Core Concepts & Repo V3](https://automerge.org/docs/reference/concepts/)
5. [Loro CRDT — Shallow Snapshots & History Redaction](https://loro.dev/docs/concepts/shallow_snapshots)
6. [Loro CRDT — Loro 1.0 Architecture & Benchmarks](https://loro.dev/blog/v1.0)
7. [Loro CRDT — JS/WASM Benchmarks](https://loro.dev/docs/performance)
8. [PkgPulse — Yjs vs. Automerge vs. Loro: CRDT Libraries 2026 (Apr 12, 2026)](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)
