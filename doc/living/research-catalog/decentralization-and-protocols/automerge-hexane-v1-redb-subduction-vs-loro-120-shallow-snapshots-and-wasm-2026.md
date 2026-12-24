# Automerge Mid-2026 (Hexane v1, redb, Iroh v1.0 Subduction & BeeKEM) vs. Loro 1.20 (Shallow Redaction & Wasm Hygiene)

- **Slug**: `automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026`
- **Category**: Local-First CRDTs, Columnar Storage, E2EE Sync & Wasm Packaging
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Automerge Hexane/redb vs. Loro 1.20 Shallow Redaction for id Starter](./automerge-hexane-redb-vs-loro-120-shallow-redaction-for-id-starter.md)
  - [Automerge 3.5 vs. Loro 1.20 vs. Yjs 13.6 CRDT Comparison (2026)](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
  - [Loro CRDT & Diamond Types (Late 2026 Refresh)](./loro-crdt-and-diamond-types-late-2026-refresh.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By mid-to-late **2026**, **Automerge** and **Loro (`1.20.0`)** both closed major production bottlenecks in local-first sync, but along distinct axes ([This Month in Automerge: July '26](https://automerge.org/blog/2026-july/), [Automerge 3.0](https://automerge.org/blog/automerge-3/), [Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots), [loro-crdt v1.20.0](https://www.jsdelivr.com/package/npm/loro-crdt)). **Automerge** followed its `3.0` compressed-in-memory architecture (dropping *Moby Dick* RAM from **700 MB → 1.3 MB** and pathological loads from **17 hours → 9 seconds**) with **Hexane v1** (**2–9x faster** columnar storage), a **`redb`-backed sync server**, **Subduction over `iroh v1.0`** (plus early Cloudflare Durable Objects ports), a **Document Anonymizer**, and the **BeeKEM** concurrent TreeKEM paper powering **Keyhive** E2EE. **Loro `1.20.0`** countered with **Git-like shallow snapshots** (**70–90% size reduction** and permanent history redaction), **undo-safe mergeable containers** (`ensureMergeableMap`), and **Fugue** text + movable trees—while exposing subtle Wasm `sourceMappingURL` and bundler nuances.

## 2. Production Architecture Comparison (Mid–Late 2026)

| Dimension | Automerge (`3.x` + July 2026 Stack) | Loro (`1.20.0`) |
| --- | --- | --- |
| **Storage & Runtime Memory** | Compressed runtime columnar representation (**700 MB → 1.3 MB** on *Moby Dick*) + **Hexane v1** rewrite (**2–9x faster** benchmarks) ([Automerge 3.0](https://automerge.org/blog/automerge-3/), [July '26](https://automerge.org/blog/2026-july/)) | Fast document loading, time travel & **shallow snapshots** (`mode: "shallow-snapshot"`, typically **70–90% smaller**) ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)) |
| **History Redaction & Undo** | Full immutable history by default; new **Document Anonymizer** (Rust/JS/CLI) strips content for bug repros while preserving structure | Shallow snapshots **permanently remove deleted sensitive data** from history (requires peer sync coordination before trimming); `ensureMergeable*` preserves container identity across undo ([loro-crdt 1.20.0](https://www.jsdelivr.com/package/npm/loro-crdt)) |
| **Sync Server & P2P Transport** | **`redb`-backed sync server** (write batching, avoids ext4 inode exhaustion); hardened `automerge-repo` (malformed peer isolation, bounded concurrency); **Subduction on `iroh v1.0`** & early Cloudflare Durable Objects ports ([July '26](https://automerge.org/blog/2026-july/)) | Transport-agnostic delta/version-vector sync (`Rust`, `JS/Wasm`, `Swift`) ([loro-dev/loro](https://github.com/loro-dev/loro)) |
| **E2EE & Access Control** | **Keyhive** + **BeeKEM** (concurrent TreeKEM CGKA) designed specifically for offline/concurrent group key agreement ([July '26](https://automerge.org/blog/2026-july/)) | Application-managed encryption layer |
| **Wasm & Bundler Gotchas** | Improved Wasm crash error reporting + C API `sync()` memory-leak fix ([July '26](https://automerge.org/blog/2026-july/)) | Release `loro_wasm_bg.wasm` embeds `sourceMappingURL` pointing to `unpkg.com/loro-crdt-map@...` (strip in production for privacy); plain esbuild/Rollup need `loro-crdt/base64` or manual `.wasm` copy ([loro-crdt 1.20.0](https://www.jsdelivr.com/package/npm/loro-crdt)) |

## 3. Trade-Offs & Failure Modes

- **Loro Shallow Snapshot Coordination**: Trimming history with `shallow-snapshot` permanently removes older operations; if offline peers have not yet synced past the chosen `frontiers`, they cannot merge cleanly against the trimmed snapshot without archiving or re-bootstrapping ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).
- **Loro `setContainer` vs. `ensureMergeable*` Undo Trap**: Undoing the deletion of a map key created with `map.setContainer(key, new LoroMap())` creates a *new* container ID, stranding concurrent edits on the old ID—whereas `map.ensureMergeableMap(key)` preserves parent/key/type identity (provided no regular ancestor was reconstructed) ([loro-crdt 1.20.0](https://www.jsdelivr.com/package/npm/loro-crdt)).
- **Automerge `iroh v1.0` Browser Gap**: Automerge's July 2026 update explicitly notes that while Subduction over `iroh v1.0` is promising on desktop and mobile, **browser support remains weak**, reinforcing the need for WebSocket/Durable Object sync relays alongside native Iroh peers.

## 4. Concrete Relevance to `developing-today/code` (`id`, `fleet` & Cloudflare DO)

- **Self-Hosted Sync Server Storage (`redb`)**: Automerge's shift away from ext4 per-document files (inode exhaustion & block padding) to batched **`redb`** directly validates using embedded transactional KV stores (or DO SQLite) for `id` sync hubs.
- **Privacy-Clean Wasm Builds & Undo Semantics**: If `id` web clients use `loro-crdt 1.20.0`, strip the `sourceMappingURL` custom section in production builds (avoiding external `unpkg.com` requests) and standardize on `ensureMergeable*` for nested collaborative maps.

## 5. Verification & Epistemic Notes

- **Verified Facts**: Automerge `3.0` memory/load figures (700 MB → 1.3 MB *Moby Dick*; 17 hours → 9 seconds; `ImmutableString`), July 2026 Hexane v1 (2–9x faster), Document Anonymizer, `redb` sync server storage, hardened `automerge-repo`, Subduction `iroh v1.0` upgrade & browser caveat, Cloudflare Durable Objects ports, BeeKEM/Keyhive, and Wasm crash/C API `sync()` fixes are verified from `automerge.org`. Loro `1.20.0` shallow snapshots (70–90% size reduction, redaction & peer coordination), `ensureMergeable*` vs. `setContainer` undo behavior, and `loro_wasm_bg.wasm` `sourceMappingURL` / esbuild/Rollup packaging rules are verified from `loro.dev`, `github.com/loro-dev/loro`, and `jsdelivr.com/package/npm/loro-crdt`.
