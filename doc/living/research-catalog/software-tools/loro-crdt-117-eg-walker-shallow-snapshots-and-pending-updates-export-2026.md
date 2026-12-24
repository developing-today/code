---
slug: loro-crdt-117-eg-walker-shallow-snapshots-and-pending-updates-export-2026
title: "Loro CRDT (loro-crdt@1.17.0 / loro.js@0.4.0, 2026): Eg-walker Replay, 70–90% Smaller Shallow Snapshots & exportPendingUpdates()"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - loro-117-shallow-snapshots-vs-automerge-30-for-id.md
---

# `Loro CRDT` (`loro-crdt@1.17.0` / `loro.js@0.4.0`, 2026): `Eg-walker` Replay, `70–90%` Smaller Shallow Snapshots & `exportPendingUpdates()`

## Summary

**`Loro`** (`loro.dev`, `loro-dev/loro`, Rust core with Wasm `loro-crdt@1.17.0`, pure-TypeScript `loro.js@0.4.0`, and Swift bindings) implements the **Event Graph Walker (`Eg-walker`)** algorithm to deliver fast local edits, Git-like time travel, and low memory overhead without permanent tombstones—standing out in 2026 for **`shallow-snapshot` exports** (`70–90%` smaller payloads + permanent PII/GDPR history redaction) and **`exportPendingUpdates()`** for safely persisting out-of-order causal imports.

## Architecture & Evolution

- **`Eg-walker` Core**: Separates the compact causal event graph from transient CRDT replay structures, avoiding the permanent tombstone bloat of classic RGA/YATA CRDTs while keeping full version-control time travel (`VersionVector` & `Frontiers`).
- **Shallow Snapshots (`mode: "shallow-snapshot"`)**:
  - Works like `git clone --depth`: retains current document state from chosen `frontiers` while stripping older edit history—typically reducing snapshot size by **`70–90%`**.
  - **Privacy & Compliance Redaction**: Deleting sensitive text (e.g., accidentally pasted secrets/PII) and exporting a shallow snapshot permanently removes the sensitive bytes from the active history (after archiving full history separately if needed).
- **Out-of-Order Sync Safety (`exportPendingUpdates()`, `loro-crdt@1.17.0` / `loro.js@0.4.0`)**:
  - Standard `snapshot` and `update` exports intentionally exclude remote operations waiting on missing causal predecessors; `exportPendingUpdates()` lets apps persist those buffered operations across restarts so no remote edits are lost during flaky offline sync.

## Design Trade-Offs & Failure Modes

- **Shallow Snapshot Sync Horizon**: A peer holding only a shallow snapshot **cannot** import updates originating _before_ the shallow start frontier—teams must coordinate before trimming so active offline devices aren't stranded.
- **No Built-In E2EE / Access Control**: Unlike `Automerge` + `Keyhive` or `p2panda`, `Loro` focuses purely on CRDT data structures and delegates networking and encryption to the host layer (e.g., `Iroh`).

## Cross-Platform, Wasm & Android Implications

- Native Rust crate for `id`/`Fleet`, Wasm (`loro-crdt@1.17.0`) or zero-Wasm pure-TS (`loro.js@0.4.0`) for browsers/Cloudflare Workers, and official Swift bindings for Apple devices.

## Concrete Relevance to `developing-today/code`

- **`id` CRDT Selection**: Compare **[`Loro 1.17` shallow snapshots vs. `Automerge 3.0` for `id`](loro-117-shallow-snapshots-vs-automerge-30-for-id.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Eg-walker` architecture, `shallow-snapshot` API (`70–90%` typical size reduction, PII redaction, cannot import pre-frontier updates), `VersionVector`/`Frontiers`, and `exportPendingUpdates()` availability in `loro-crdt@1.17.0` (Wasm) and `loro.js@0.4.0` (pure TypeScript) are verified from `loro.dev/docs/concepts/shallow_snapshots` (Oct 22, 2026), `loro.dev/docs/api/js` (Jun 16, 2026), and `github.com/loro-dev/loro`.

## Primary Citations

- [`Loro` Docs — Shallow Snapshots & History Redaction (Oct 22, 2026)](https://loro.dev/docs/concepts/shallow_snapshots)
- [`Loro` Docs — JS/Wasm API Reference (`loro-crdt@1.17.0`, `loro.js@0.4.0`, `exportPendingUpdates()`, Jun 16, 2026)](https://loro.dev/docs/api/js)
- [GitHub — `loro-dev/loro` (Rust, Wasm & Swift CRDTs)](https://github.com/loro-dev/loro)
