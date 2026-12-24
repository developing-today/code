---
slug: rust-libp2p-057-vs-iroh-10-transport-decision-for-id-and-fleet
title: "Documenting When id & Fleet Stay on Iroh 1.0 vs. Bridging to rust-libp2p 0.57"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - rust-libp2p-055-to-057-2025-2026-rust-2024-modular-swarm-autonat-dcutr-gossipsub-wasm-transports-and-iroh-tradeoffs-2026.md
---

# Documenting When `id` & `Fleet` Stay on `Iroh 1.0` vs. Bridging to `rust-libp2p 0.57`

## Starter Summary

Applies [`rust-libp2p 0.55`–`0.57.1`'s modular `Swarm`, `WebTransport` Wasm crates, and `0.x` breaking-change cadence](rust-libp2p-055-to-057-2025-2026-rust-2024-modular-swarm-autonat-dcutr-gossipsub-wasm-transports-and-iroh-tradeoffs-2026.md) to define clean transport boundaries for `id` and `Fleet`.

## Key Questions for `r2` Promotion

1. **Dependency & Upgrade Cost**: Quantify compile-time and upgrade overhead of `libp2p 0.57` vs. `iroh 1.0`.
2. **Federation Gateway**: Sketch an optional gateway pattern if `id` ever needs `Kademlia`/`Gossipsub` interop without polluting core `Iroh` clients.

## Primary Citations

- [Docs.rs — `libp2p 0.57.1`](https://docs.rs/libp2p)
