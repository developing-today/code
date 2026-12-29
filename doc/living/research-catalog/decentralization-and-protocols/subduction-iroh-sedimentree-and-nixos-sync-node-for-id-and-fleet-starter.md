---
title: "`subduction_iroh`, Sedimentree & NixOS Sync Node Prototype for `id` and `Fleet` (Starter)"
lane: "decentralization-and-protocols"
batch: "lane2-b061"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
---

# `subduction_iroh`, Sedimentree & NixOS Sync Node Prototype for `id` and `Fleet` (Starter)

> **Status**: `r1` starter draft seeded from [Subduction, Sedimentree & `subduction_iroh` Encrypted P2P CRDT Sync (2026)](./subduction-sedimentree-and-subduction-iroh-encrypted-p2p-crdt-sync-2026.md).

## Goal

Prototype an untrusted, encrypted CRDT sync relay for `id` and `Fleet` using **`subduction_iroh`**, **`subduction_http_longpoll`** fallback, and the upstream **NixOS flake module** from `inkandswitch/subduction`, alongside [Keyhive 0.6 & `automerge-repo 3`](./keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter.md).

## Open Design Questions

- Benchmark Sedimentree leading-zero-byte strata diff round-trips over `subduction_iroh` vs. `subduction_websocket` on mobile Wi-Fi/cellular transitions.
- Evaluate `alexjg/samod` (`samod-core` sans-IO) vs. `subduction_core` for FFI embedding in Android/Roc clients while Subduction's API stabilizes.
- Confirm Loro `1.20.0` DoS guardrails (`#1349`) as our baseline requirement for any production CRDT surface.
