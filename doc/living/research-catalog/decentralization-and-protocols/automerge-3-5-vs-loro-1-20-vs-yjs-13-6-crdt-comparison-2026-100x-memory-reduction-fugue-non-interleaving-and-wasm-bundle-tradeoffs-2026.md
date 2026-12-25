---
slug: automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026
title: "CRDT Engines in 2026: Automerge 3.0–3.5 (100x Memory Reduction & Git-Like DAG), Loro 1.20 (Fugue Non-Interleaving & Time-Travel), vs. Yjs 13.6 (29 KB Pure-JS & Mature Editor Bindings)"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - automerge-35-vs-loro-120-wasm-budget-for-id-web.md
  - iroh-090-canary-and-10-roadmap-2025-2026-protocol-decoupling-irpc-rewritten-iroh-blobs-and-browser-wasm-milestones-2026.md
---

# CRDT Engines in 2026: `Automerge 3.0`–`3.5` (`100x` Memory Reduction & Git-Like DAG), `Loro 1.20` (`Fugue` Non-Interleaving & Time-Travel), vs. `Yjs 13.6` (`29 KB` Pure-JS & Mature Editor Bindings)

## Summary

By 2026, the three leading MIT-licensed collaborative CRDT engines have converged on distinct architectural niches: **`Yjs 13.6.33`** (`~29 KB` gzipped pure JS, `YATA`, default tombstone GC, mature Tiptap/ProseMirror/CodeMirror/Monaco bindings), **`Automerge 3.5.0`** (`~1.15 MB` gzipped Rust+Wasm, `3.0` rewrite reporting up to **`100x` lower memory** vs. `2.x`, first-class Git-like change DAG with fork/merge/diff/attribution + `@automerge/automerge-repo`), and **`Loro 1.20.0`** (`~1.5 MB` gzipped Rust+Wasm, **`Fugue`** maximal non-interleaving text algorithm + full checkout/fork/revert time-travel).

## Comparative Matrix (2026 Verified State)

| Engine                | Core / Algorithm      | Web Bundle (Gzipped) | Version History & Branching                                 | Editor Ecosystem                                                   |
| :-------------------- | :-------------------- | :------------------- | :---------------------------------------------------------- | :----------------------------------------------------------------- |
| **`Yjs 13.6.33`**     | Pure JS / `YATA`      | `~29 KB` (no Wasm)   | GCs deleted history by default                              | Production-mature (Tiptap, ProseMirror, CodeMirror, Monaco, Quill) |
| **`Automerge 3.5.0`** | Rust + Wasm           | `~1.15 MB`           | Native Git-like DAG (hash, parents, actor, fork/merge/diff) | `@automerge/automerge-repo`, beta ProseMirror & CodeMirror         |
| **`Loro 1.20.0`**     | Rust + Wasm / `Fugue` | `~1.5 MB`            | Full checkout, fork & revert to any past version            | Pre-1.0 `loro-prosemirror` & `loro-codemirror`                     |

## Design Trade-Offs & Failure Modes

- **History Growth**: Both `Automerge` and `Loro` retain full edit history by design, so saved files grow with edit history as well as live content—requiring periodic shallow snapshots/compaction policies for long-lived documents.
- **Wasm Cold-Start Budget**: `1.15–1.5 MB` gzipped Wasm bundles are fine for desktop/local-first apps (`id`) and Rust-native services, but heavy for lightweight public web pages compared to `Yjs`'s `29 KB` JS.

## Concrete Relevance to `developing-today/code`

- **`id` Collaborative Docs**: Evaluate **[`Automerge 3.5` vs. `Loro 1.20` Wasm cold-start & Rust-native sync over `Iroh` for `id`](automerge-35-vs-loro-120-wasm-budget-for-id-web.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Yjs 13.6.33` (`~29 KB` gzipped, pure JS `YATA`), `Automerge 3.5.0` (`~1.15 MB` gzipped Wasm, `@automerge/automerge-repo`, Git-like DAG), `Loro 1.20.0` (`~1.5 MB` gzipped Wasm, `Fugue` algorithm, pre-1.0 editor bindings), and MIT licensing for all three are verified from PkgPulse's April 12, 2026 guide.
- **Project-Reported Benchmark**: `Automerge 3.0`'s _"up to 100x lower memory use and faster loading"_ vs. `Automerge 2.x` is an upstream release-note claim that should be validated on `id`'s actual document shapes.

## Primary Citations

- [PkgPulse — `Yjs` vs. `Automerge` vs. `Loro`: CRDT Libraries 2026 (Updated Apr 12, 2026)](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)
