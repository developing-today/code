# TinyBase (`v5.4`–`v7.x`, 2025–2026): Reactive Local-First `MergeableStore` LWW-Map CRDT, First-Class `null`, Cloudflare Durable Objects & `TinyTick`

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b045`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [James Pearce (TinyBase Author) — `v5.4`, `TinyTick`, `create-tinybase` & `v7.x` Releases](https://bsky.app/profile/jamespearce.bsky.social)
  - [Progressive Web Apps — Offline-First Data & Sync: TinyBase `MergeableStore` Field-Level LWW-Map CRDT (Sep 24, 2026)](https://progressivewebapps.com/architecture/offline-first/)
  - [Track Awesome Vite — `vite-tinybase` & Cloudflare Integrations (2026)](https://www.trackawesomelist.com/vitejs/awesome-vite/)

## Executive Summary

**TinyBase** (TypeScript/JavaScript, zero-dependency reactive data store) carved out a pragmatic middle ground in the 2025–2026 local-first ecosystem between heavyweight sequence/document CRDTs (Automerge, Yjs, Loro) and full client-side SQL engines (LiveStore, Evolu). Anchored by its **`MergeableStore`** (a **field-level LWW-map CRDT** using Hybrid Logical Clocks), TinyBase added first-class **Cloudflare Durable Objects** WebSocket synchronization (`v5.4`), the **`TinyTick`** background task-scheduler sister library (Mar 2025), the **`create-tinybase`** CLI scaffolder (TypeScript, Cloudflare, SQLite, PGlite), and **`v7.x`** ("The One With Null", adding first-class `null` semantics across cells, values, and SQLite adapters).

## Architecture: Field-Level LWW-Map CRDT (`MergeableStore`)

1. **Avoiding Row-Level Lost Updates Without Full Sequence Overhead**: As highlighted in 2026 offline-first architecture reviews, naive row-level Last-Write-Wins destroys concurrent edits to different columns of the same row. TinyBase's `MergeableStore` tracks HLC timestamps **per cell/field** (an LWW-map CRDT), letting concurrent edits to `title` and `dueDate` merge cleanly without needing a central arbiter or a multi-megabyte Wasm CRDT graph.
2. **Cloudflare Durable Objects & Pluggable Persistence**: Since `v5.4`, TinyBase ships a turnkey **Cloudflare Durable Objects** WebSocket synchronizer backed by strongly consistent Durable Object storage, alongside client persisters for browser IndexedDB/localStorage, SQLite, PGlite, and React Native / Expo.
3. **`v7.x` ("The One With Null") & `TinyTick`**: Historically, TinyBase's omission of `null` values caused impedance friction with SQL/JSON schemas; `v7.x` resolved this with native `null` cell/value support. Sister project **TinyTick** handles the operational half of local-first apps—scheduling background fetches, sync retries, and cache eviction.

## Trade-Offs vs. Automerge, Loro, Evolu & LiveStore

| Engine                            | Core Model                                                               | Best Fit                                                             | Key Limitation                                                                  |
| :-------------------------------- | :----------------------------------------------------------------------- | :------------------------------------------------------------------- | :------------------------------------------------------------------------------ |
| **TinyBase `v7.x`**               | Reactive tabular store + **field-level LWW-map CRDT** (`MergeableStore`) | Lightweight JS/TS apps, Cloudflare Durable Objects, forms/dashboards | Not a rich-text/sequence CRDT (no Fugue/Peritext); no built-in E2EE relay layer |
| **Automerge `3.5` / Loro `1.20`** | Full document/rich-text CRDTs (Rust -> Wasm)                             | Collaborative text editors, deep nested JSON/tree merges             | Larger Wasm payload & history-compaction complexity                             |
| **LiveStore / Evolu**             | Event-sourced SQLite / E2EE SQLite + RBSR                                | Complex relational SQL queries or zero-knowledge E2EE sync           | Heavier SQLite-in-Wasm runtime than pure-JS TinyBase                            |

## Relevance to `developing-today/code`

For lightweight **Launchpad / Cloudflare Workers** admin UIs, settings dashboards, or browser companion tools that do not require collaborative rich-text editing or E2EE relay privacy, TinyBase `v7.x` + Cloudflare Durable Objects offers a fraction of the bundle and operational complexity of full Wasm CRDTs—while `id` itself continues to favor Rust-native CRDT/Iroh/E2EE stacks.

## Related Research

- Starter synthesis: [TinyBase `v7` `MergeableStore` & Cloudflare Durable Objects vs. LiveStore & Automerge for `id` Web](./tinybase-v7-mergeablestore-and-cloudflare-durable-objects-vs-livestore-and-automerge-for-id-web-2026.md)
- Companion local-first stacks: [Automerge `3.5` vs. Loro `1.20` vs. Yjs `13.6`](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md), [LiveStore Event-Sourced SQLite on Cloudflare](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md), [Evolu Local-First E2EE SQLite + RBSR](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md), and [Jazz CoValues](./jazz-covalues-cojson-e2ee-local-first-crdt-2026.md)
