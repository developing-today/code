---
slug: yjs-v14-yrs-y-crdt-vs-loro-automerge-2026
title: "Yjs (v14 RC, 2026) & y-crdt (Yrs / y-octo) vs. Loro & Automerge: Bundle Size, GC Trade-Offs & Multi-Language Bindings"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - yrs-y-octo-rust-yjs-wire-interop.md
  - ../crosscutting/latency-ladder.md
---

# Yjs (`v14` RC, 2026) & `y-crdt` (`Yrs` / `y-octo`) vs. Loro & Automerge: Bundle Size, GC Trade-Offs & Multi-Language Bindings

## Summary

Twelve years after its debut, **Yjs** (`v14` release candidate series in 2026, ~22,900 GitHub stars) remains the most widely deployed real-time collaborative editing CRDT on the web—distinguished by its tiny **~84 KB minified JS bundle**, aggressive **tombstone garbage collection**, swappable transport providers (WebSocket, WebRTC, Matrix, Hypercore), and full cross-language binary wire compatibility via Rust's **[`y-crdt` (`yrs`) and AFFiNE's `y-octo`](yrs-y-octo-rust-yjs-wire-interop.md)**.

## Architecture & Evolution

- **Shared Types & Garbage Collection**:
  - Exposes `Y.Text` (rich text), `Y.Array`, `Y.Map`, and `Y.XmlFragment` with deterministic offline/concurrent merges, built-in `UndoManager`, and explicit snapshots.
  - Unlike Loro `1.0` and Automerge `3.x` (which preserve complete Git-like edit history by default), Yjs drops deleted tombstone content via garbage collection—keeping long-lived document sizes and parse times small at the cost of full time-travel branching.
- **Native Multi-Language Ports (`y-crdt` & `y-octo`)**:
  - `y-crdt` (`yrs` Rust core) carries the exact Yjs binary format to Python (`pycrdt`), Swift (`yswift`), Kotlin (`ykt`), C# (`ydotnet`), Ruby (`yrb`), C-FFI (`yffi`), and Wasm (`ywasm`); `y-octo` provides an alternative Rust implementation built by AFFiNE.
- **2026 Landscape Comparison**:
  - **Bundle Weight**: Yjs JS (~84 KB minified, zero Wasm) vs. Loro (`~3 MB` uncompressed Wasm before gzip/brotli).
  - **Rich Text & History**: Automerge `3.x` integrated Peritext + columnar storage; Loro `1.0` added Fugue + Kleppmann Movable Trees + Shallow Snapshots; Yjs leads on battle-tested editor bindings (Tiptap, ProseMirror, CodeMirror) and storage/sync provider ecosystems.

## Design Trade-Offs & Failure Modes

- **No Full Branching History by Default**: Turning on Yjs GC prevents reconstructing arbitrary historical branches; apps needing Git-like fork/merge/blame workflows should choose Loro `1.0` or Automerge `3.x`.
- **Single-Implementation Portability vs. Provider Portability**: While Yjs sync providers are freely swappable without touching editor code, migrating stored documents _out_ of any CRDT binary format requires explicit JSON/snapshot export.

## Cross-Platform, Wasm & Android Implications

- Best-in-class browser footprint (~84 KB minified JS) paired with native Rust (`yrs`/`y-octo`), Swift (`yswift`), and Android Kotlin (`ykt`) bindings sharing one wire format.

## Concrete Relevance to `developing-today/code`

- **Collaborative Rich-Text Editors (`id`, `launchpad`)**: If an `id` or `launchpad` surface embeds a web rich-text editor (Tiptap/CodeMirror) with Rust server persistence and Android clients (`ykt`), **Yjs + `yrs`** offers the smallest browser bundle and broadest editor integration—whereas **Loro `1.0` / Automerge `3.0`** win when full Git-like history or Movable Trees are required.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Yjs `v14` RC series (2026), ~84 KB minified JS bundle vs. Loro ~3 MB uncompressed Wasm, default GC vs. snapshots, `y-crdt` (`yrs`, `pycrdt`, `yswift`, `ykt`, `yffi`, `ywasm`) and `y-octo` Rust ports, and Automerge `3.x` Peritext/columnar milestones are verified from `github.com/yjs/yjs` and 2026 FAUN/Taskade comparative audits.

## Primary Citations

- [GitHub — `yjs/yjs`: Shared Data Types, Providers & `y-crdt`/`y-octo` Ports](https://github.com/yjs/yjs)
- [FAUN.dev — Loro vs Yjs: CRDT Libraries Comparison (2026)](https://faun.dev/toolbox/loro-vs-yjs/)
- [FAUN.dev — Automerge vs Yjs: CRDT Libraries Comparison (2026)](https://faun.dev/toolbox/automerge-vs-yjs/)
- [Taskade — History of CRDTs (2026): Yjs, Automerge, Loro & Peritext](https://www.taskade.com/blog/crdt-history)
