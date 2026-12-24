---
slug: iroh-090-canary-and-10-roadmap-2025-2026-protocol-decoupling-irpc-rewritten-iroh-blobs-and-browser-wasm-milestones-2026
title: "Iroh 0.90 Canary Series & 1.0 Roadmap (Jul 2025 – Feb 2026): Complete iroh-blobs irpc Rewrite, Separate Protocol Repos (blobs/gossip/docs) & Browser Wasm Transport Milestones"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - iroh-blobs-090-irpc-upgrade-plan-for-id.md
  - automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md
---

# `Iroh` `0.90` Canary Series & `1.0` Roadmap (Jul 2025 – Feb 2026): Complete `iroh-blobs` `irpc` Rewrite, Separate Protocol Repos (`blobs`/`gossip`/`docs`) & Browser Wasm Transport Milestones

## Summary

On the path to **`Iroh 1.0`** (roadmap updated February 9, 2026), `n0-computer` completely decoupled application protocols (**`iroh-blobs`**, **`iroh-gossip`**, and **`iroh-docs`**) out of core `iroh` into standalone repositories and version lines, while shipping **`iroh-blobs v0.90`**—a ground-up rewrite of both the filesystem and in-memory blob stores built around unified **`irpc`-backed namespace sub-APIs** (tags, remote ops, multi-peer downloads, byte-range queries, and GC retention).

## Architecture & Evolution

- **Core vs. Protocol Split**:
  - Core `iroh` focuses strictly on direct QUIC + relay-assisted peer connectivity, hole-punching, and clean custom-protocol composition (`iroh` + `iroh-blobs` + `iroh-gossip` + `iroh-willow` / `p2panda-net`).
  - Removing bundled `blobs`, `docs`, and `gossip` from core `iroh` shrinks dependency trees for peers that only need raw QUIC streams or a single protocol.
- **`iroh-blobs v0.90` `irpc` Redesign**:
  - Replaced the earlier split between low-level in-process APIs and higher-level RPC wrappers with uniform newtype sub-APIs wrapping an `irpc` client—simplifying both local embedded stores and remote node control.
- **Browser Wasm & Open Specs**:
  - Key `1.0` milestones include Wasm compilation over standard browser APIs, a single coordinated round of network-protocol breaks, finalized Rust error/async/`Bytes` types, and a published composition spec.

## Design Trade-Offs & Failure Modes

- **Canary (`0.9x`) Churn vs. `0.35.x` Stability**: `n0` explicitly framed `0.9x` as the canary track carrying breaking API/wire changes ahead of `1.0`; production deployments must pin exact compatible `iroh` + `iroh-blobs` + `iroh-gossip` minor versions together.

## Cross-Platform, Wasm & Android Implications

- Directly unlocks leaner Android/iOS binaries and browser Wasm peers for **`id`** without pulling unused `iroh-docs` or `iroh-gossip` crates.

## Concrete Relevance to `developing-today/code`

- **`id` Blob Store Migration**: Plan the **[`iroh-blobs 0.90+` `irpc` API migration & tag/GC audit for `id`](iroh-blobs-090-irpc-upgrade-plan-for-id.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `iroh-blobs v0.90` complete filesystem/in-memory store rewrite and `irpc`-backed namespace sub-APIs (Jul 4, 2025), extraction of `iroh-blobs`/`iroh-docs`/`iroh-gossip` into separate repos, and `iroh 1.0` roadmap milestones (Wasm browser support, open spec, Rust API finalization, updated Feb 9, 2026) are verified directly from `iroh.computer`.

## Primary Citations

- [Iroh Blog — `iroh-blobs v0.90` Upgrade Guide (`irpc` API & Store Rewrite, Jul 4, 2025)](https://www.iroh.computer/blog/iroh-blobs-0-90-changes)
- [Iroh Official — `1.0` Roadmap (Updated Feb 9, 2026: Protocol Extraction & Milestones)](https://www.iroh.computer/roadmap)
- [Iroh Blog — `Iroh 1.0` Roadmap: The Future Will Be Connected Directly](https://www.iroh.computer/blog/road-to-1-0)
