---
slug: subduction-hyper-axum-and-keyhive-for-id-sync-relay
title: "Evaluating subduction_hyper (axum) & Keyhive (BeeKEM) for Embedded id Sync Relays"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - automerge-35-samod-keyhive-beekem-and-subduction-hyper-2026.md
---

# Evaluating `subduction_hyper` (`axum`) & `Keyhive` (`BeeKEM`) for Embedded `id` Sync Relays

## Starter Summary

Explores mounting [`subduction_hyper` inside an existing Rust `axum` server alongside `Keyhive` (`BeeKEM`)](automerge-35-samod-keyhive-beekem-and-subduction-hyper-2026.md) for authenticated, upstream-propagating CRDT sync.

## Key Questions for `r2` Promotion

1. **`Keyhive` Threat Model Audit**: Review `Keyhive`'s written threat model for revocation gaps vs. `p2panda-encryption`.
2. **`axum` Integration**: Benchmark `subduction_hyper` WebSocket fan-out memory under 100 concurrent peers.

## Primary Citations

- [Automerge Blog — September '26 (`subduction_hyper` & `Keyhive`, Sep 24, 2026)](https://automerge.org/blog/2026-september/)
