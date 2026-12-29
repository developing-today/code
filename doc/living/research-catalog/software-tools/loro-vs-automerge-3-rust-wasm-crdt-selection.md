---
slug: loro-vs-automerge-3-rust-wasm-crdt-selection
title: "Loro 1.0 vs. Automerge 3.0: Selecting a Rust/Wasm CRDT Engine for id & launchpad"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - loro-10-eg-walker-fugue-movable-tree-shallow-snapshots-2026.md
  - ../crosscutting/latency-ladder.md
---

# Loro `1.0` vs. Automerge `3.0`: Selecting a Rust/Wasm CRDT Engine for `id` & `launchpad`

- **Related Deep Dive**: [`loro-10-eg-walker-fugue-movable-tree-shallow-snapshots-2026.md`](./loro-10-eg-walker-fugue-movable-tree-shallow-snapshots-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

Selecting between **Loro (`1.0` → `1.20.0`)** and **Automerge (`3.0` → `3.5.0`)** as the Rust/Wasm CRDT foundation for `id` and `launchpad` comes down to **four concrete technical axes**: (1) **data model** (Loro's built-in **Kleppmann Movable Tree**, **Fugue** non-interleaving rich text, and **Shallow Snapshots** vs. Automerge's JSON-document + first-class change-DAG model), (2) **Wasm cold-load footprint** (both ship ~1.15–1.54 MB gzipped Wasm vs. Yjs's ~29 KB pure JS), (3) **sync & E2EE ecosystem** (Automerge's `@automerge/automerge-repo` + Keyhive/Ink & Switch lineage vs. Loro's transport-agnostic core), and (4) **memory/history scaling** (Automerge 3's columnar rewrite vs. Loro's Eg-walker lazy block storage) ([Loro 1.0 Blog](https://loro.dev/blog/v1.0), [PkgPulse 2026 CRDT Guide](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)). Both are MIT-licensed Rust cores that compile cleanly to native Linux/macOS/Android and Wasm, making them far better suited to `id`'s Rust-native architecture than pure-JS Yjs—with **Loro winning whenever cycle-free hierarchical trees (folders/outliners/scene graphs) and Fugue text merging are core**, and **Automerge 3 winning when `@automerge/automerge-repo` sync plumbing and Ink & Switch E2EE/Keyhive alignment dominate**.

## Architecture & Evolution (2024–2026)

1. **Loro (`1.0` Oct 2024 → `1.20.0` 2026)**:
   - Built on **Eg-walker** (Joseph Gentle / Diamond-Types lineage), storing `DocState` and `History/OpLog` in integrity-checked lazy blocks so clients can start editing from `DocState` without replaying full CRDT metadata ([Loro 1.0 Blog](https://loro.dev/blog/v1.0)).
   - Ships native **Fugue** text/rich text (maximal non-interleaving), **Kleppmann Movable Tree** (globally timestamp-ordered moves that skip cycle-forming ops), **Movable List** (single-element move; note: no range-move op and `LoroText` does not support move), LWW Maps, and **Shallow Snapshots** (`depth=1`, analogous to `git clone --depth=1`) ([Loro Movable Tree](https://loro.dev/blog/movable-tree), [Reddit `r/rust` Loro 1.0](https://www.reddit.com/r/rust/comments/1gb3pdp/announcing_loro_10_a_highperformance_crdts/)).
   - Deliberately shifted its `1.0` binary encoding toward forward/backward schema extensibility over raw micro-benchmark speed (`loro-old`) so apps can upgrade without breaking stored documents ([Loro JS/WASM Benchmarks](https://loro.dev/docs/performance)).
2. **Automerge (`3.0` → `3.5.0`, 2025–2026)**:
   - Rewrote its Rust internals around compact columnar compression, reporting up to **100x lower memory usage** and faster loading compared to Automerge 2 ([PkgPulse 2026](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)).
   - Models every change as a first-class object with hash, parent dependencies, timestamp, and actor ID—pairing cleanly with `@automerge/automerge-repo` (pluggable storage + network sync) and Ink & Switch's Keyhive E2EE group-capability research.

## Head-to-Head Selection Matrix (`id` & `launchpad`)

| Dimension                    | Loro (`1.0` / `1.20.0`)                                                       | Automerge (`3.0` / `3.5.0`)                                           | Yjs (`13.6.33`, Reference Baseline)                     |
| :--------------------------- | :---------------------------------------------------------------------------- | :-------------------------------------------------------------------- | :------------------------------------------------------ |
| Core language & license      | Rust + Wasm + Swift (MIT)                                                     | Rust + Wasm + Swift/C (MIT)                                           | Pure JavaScript (MIT)                                   |
| Wasm / JS bundle (min+gz)    | ~`1.54 MB` (PkgPulse `1.20.0` build; ~`894 KB` on Loro's own benchmark build) | ~`1.15 MB` (PkgPulse `3.5.0` build)                                   | ~`29 KB` (pure JS, zero Wasm init)                      |
| Text CRDT algorithm          | **Fugue** (maximal non-interleaving) + rich text                              | RGA-derived columnar text                                             | YATA (mature, GC-enabled)                               |
| Hierarchical / Folder Tree   | **Native Kleppmann Movable Tree** (cycle-free by construction)                | No native movable tree (requires app-level cycle repair or flat maps) | No native movable tree                                  |
| Version history & compaction | Full DAG (`checkout`, `fork`, `revert`) + **Shallow Snapshots** (`depth=1`)   | Full first-class change DAG (hash, parents, actor, timestamp)         | GC drops old history by default; no native branch/merge |
| Sync & E2EE ecosystem        | Transport/E2EE agnostic (bring Iroh / WebSocket / MLS)                        | `@automerge/automerge-repo` + Keyhive E2EE ecosystem                  | `y-websocket`, `y-webrtc`, `y-indexeddb`                |
| Web editor bindings          | ProseMirror / CodeMirror (pre-1.0)                                            | ProseMirror / CodeMirror (beta / pre-1.0)                             | Mature Tiptap, ProseMirror, CodeMirror, Monaco          |

## Answering the 2 Key `r2` Questions

1. **Wasm Bundle & Cold-Load Benchmark (`id` / `launchpad`)**:
   - Independent April 2026 measurements (`PkgPulse`) put `Automerge 3.5.0` at **~1.15 MB gzipped** Wasm and `Loro 1.20.0` at **~1.54 MB gzipped** Wasm (compared to `Yjs 13.6.33` at ~29 KB pure JS), while Loro's own `crdt-benchmarks` page (`B4` = 259,778 real-world character ops; `B4 x 100` = 25.98M ops) highlights that `parseTime` rises for both Automerge and Loro when importing into non-empty documents and that Automerge's batching speed differs sharply between single-transaction replay vs. per-keystroke events ([PkgPulse 2026](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026), [Loro Performance Docs](https://loro.dev/docs/performance)).
   - **Mitigation for `launchpad` Web Cold-Load**: Never block initial page paint on either 1.1–1.5 MB Wasm module. Render static/cached shell state (or lightweight Cap'n Web control-plane RPC) immediately, stream-compile the CRDT Wasm module asynchronously in a Web Worker, and use **Shallow Snapshots** (Loro) or compacted snapshots (Automerge) so cold-load import stays under `50 ms` on mobile browsers.
2. **Movable Tree Requirement (`id` & `launchpad` Workspace Outlines)**:
   - If `id` and `launchpad` model user-editable nested folders, document outlines, or scene graphs where two offline peers can concurrently move folder A under B and B under A, **flat key-value parent-pointer maps can silently form disconnected cycles** unless you write and prove a custom cycle-breaking reconciler.
   - **Loro's built-in Kleppmann Movable Tree** eliminates that entire bug class natively. Conversely, if `id`'s core store stays a flat content-addressed blob/tag graph (with hierarchy derived purely from immutable references or server-ordered manifests), a Movable Tree is unnecessary and **Automerge 3**'s smaller Wasm bundle (~25% smaller than Loro in PkgPulse's build) + `automerge-repo`/Keyhive alignment becomes more attractive.

## Failure Modes & Operational Trade-Offs

- **Unbounded History Growth**: Both Loro and Automerge retain full edit history by design; long-lived documents grow monotonically unless apps schedule periodic compaction (Loro Shallow Snapshots) and handle offline peers whose frontier predates the truncation point (requiring a full snapshot resync).
- **Pre-1.0 Browser Editor Bindings**: Both Loro and Automerge have younger ProseMirror/CodeMirror bindings than Yjs. For `id`'s custom Rust/web UI, bind directly to the CRDT text/tree state API rather than assuming turnkey Tiptap/Monaco parity.
- **Loro Range-Move Limitation**: `LoroMovableList` moves one element at a time and `LoroText` does not support move ops; block-level rich-text drag-and-drop should represent blocks as `LoroTree` nodes (each holding a `LoroText` leaf) rather than moving character ranges inside one giant `LoroText` ([Reddit `r/rust` Loro 1.0](https://www.reddit.com/r/rust/comments/1gb3pdp/announcing_loro_10_a_highperformance_crdts/)).

## Cross-Platform, Wasm & Android Implications

- **Native Rust & Android (`id` Mobile / Desktop)**: Because both Loro and Automerge are native Rust crates, desktop (`Linux`/`macOS`) and Android (`aarch64-linux-android` via UniFFI / `cargo-ndk` with `16 KB` ELF alignment) pay **zero** Wasm overhead and share the exact same Rust data model as `Fleet` relays.
- **Browser Wasm (`launchpad`)**: Stream-instantiate the Wasm binary inside a SharedWorker/WebWorker backed by OPFS/IndexedDB so UI frames never jank during snapshot import.

## Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (Primary Selection Rubric)**:
  - **Choose Loro (`1.x`)** if `id` workspaces require native offline-safe hierarchical trees (folders, outliners, block trees), Fugue anti-interleaving collaborative text, and Shallow Snapshots (`depth=1`) over `id`'s own Iroh QUIC + E2EE transport.
  - **Choose Automerge (`3.x`)** if `id` prioritizes adopting Keyhive E2EE group capabilities / `@automerge/automerge-repo` sync primitives and keeps workspace hierarchy as flat content-addressed links rather than mutable trees.
- **`Launchpad`**: Hydrate the chosen Rust CRDT Wasm module asynchronously in a Web Worker after initial SSR/shell paint to mask the `1.15`–`1.54 MB` gzipped Wasm download.
- **`Roc`, `Super` & `Fleet`**: Keep CRDT binary deltas opaque at the `Fleet` relay layer (so relays remain zero-knowledge under E2EE) and expose document state transitions to `Roc` apps and `Super` agents through a narrow, engine-agnostic trait (`apply_delta`, `export_snapshot`, `frontiers`).

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**:
  - Loro `1.0`+ provides Rust/Wasm/Swift bindings, Eg-walker lazy block storage, Fugue text, Kleppmann Movable Tree, single-element `LoroMovableList`, and Shallow Snapshots (`depth=1`), and documented its compatibility-first `1.0` encoding trade-off on `loro.dev/docs/performance` ([Loro 1.0 Blog](https://loro.dev/blog/v1.0), [Loro Performance](https://loro.dev/docs/performance), [Loro Movable Tree](https://loro.dev/blog/movable-tree)).
  - PkgPulse's April 2026 comparison measured min+gzip bundles at ~`29 KB` (`Yjs 13.6.33`), ~`1.15 MB` (`Automerge 3.5.0` Wasm), and ~`1.54 MB` (`Loro 1.20.0` Wasm), and noted both Automerge and Loro editor bindings remain pre-1.0/beta ([PkgPulse 2026](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)).
- **Vendor Claims (Validate Locally)**:
  - Loro's "10–100x faster document import" (vs. earlier Loro) and Automerge 3's "up to 100x lower memory use" (vs. Automerge 2) are project-reported against their own prior versions; run a 100k-op `id` document trace benchmark measuring import latency, peak RSS, and `.gz` Wasm size on both crates before finalizing the lock-in.
- **Speculation**:
  - Long-term convergence of Keyhive E2EE with non-Automerge CRDT engines (like Loro) is plausible given Keyhive's transport/payload separation, though turnkey integration currently favors Automerge.

## Primary Citations

- [Loro Blog — Loro 1.0 Architecture, Eg-walker & Shallow Snapshots](https://loro.dev/blog/v1.0)
- [Loro Docs — JS/WASM Benchmarks (`B1`–`B4`, `B4 x 100`, Oct 2026)](https://loro.dev/docs/performance)
- [Loro Blog — Movable Tree CRDTs & Loro's Implementation](https://loro.dev/blog/movable-tree)
- [PkgPulse — Yjs vs. Automerge (`3.5.0`) vs. Loro (`1.20.0`): CRDT Libraries 2026 (Apr 12, 2026)](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)
- [Reddit `r/rust` — Announcing Loro 1.0 (`LoroMovableList` / `LoroText` Scope Notes)](https://www.reddit.com/r/rust/comments/1gb3pdp/announcing_loro_10_a_highperformance_crdts/)
