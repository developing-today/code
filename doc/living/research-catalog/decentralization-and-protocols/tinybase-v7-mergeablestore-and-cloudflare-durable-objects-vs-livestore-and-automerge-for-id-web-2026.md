# TinyBase `v7` `MergeableStore` & Cloudflare Durable Objects vs. LiveStore & Automerge for `id` Web

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b045`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

Where does **TinyBase `v7.x`** (`MergeableStore` field-level LWW-map CRDT + Cloudflare Durable Objects + `TinyTick`) fit in `developing-today/code`'s browser/edge architecture relative to **LiveStore**, **Evolu**, and **Automerge/Loro**?

## Selection Heuristic

- **TinyBase `v7.x` + Durable Objects**: Fastest path for lightweight reactive tabular UIs (Launchpad/control-plane dashboards, offline-capable settings, non-E2EE collaborative tables) needing minimal JS bundle size and first-class `null` support.
- **Automerge `3.5` / Loro `1.20`**: Required whenever concurrent character-level rich text or arbitrary nested document merges are needed.
- **Evolu / Iroh-backed Rust CRDT**: Required whenever end-to-end encryption against untrusted relays is mandatory (`id`).

## Related Research

- Primary deep dive: [TinyBase (`v5.4`–`v7.x`, 2025–2026)](./tinybase-v54-to-v7-2025-2026-reactive-local-first-mergeablestore-lww-crdt-cloudflare-durable-objects-and-tinytick-2026.md)
- Companion local-first stacks: [Automerge `3.5` vs. Loro `1.20` vs. Yjs `13.6`](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md) and [LiveStore Event-Sourced SQLite on Cloudflare](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md)
