---
slug: iroh-1-0-relay-migration-and-gossip-0102-for-id
title: "Auditing Iroh 1.0 Upgrade & 0.35x Public Relay Sunset (Dec 31, 2026) for id"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-01-15"
related_items:
  - iroh-1-0-and-iroh-gossip-0102-direct-quics-hyparview-plumtree-2026.md
---

# Auditing `Iroh 1.0` Upgrade & `0.35x` Public Relay Sunset (Dec 31, 2026) for `id`

## Starter Summary

Tracks migrating `id` to [`Iroh 1.0` and `iroh-gossip 0.102+`](iroh-1-0-and-iroh-gossip-0102-direct-quics-hyparview-plumtree-2026.md) ahead of the **December 31, 2026** public relay shutdown for `0.35x` clients, and evaluates self-hosting open-source `iroh-relay` nodes on `Fleet`.

## Key Questions for `r2` Promotion

1. **Version Pin Audit**: Confirm current `iroh` and `iroh-gossip` versions in `developing-today/code/Cargo.lock`.
2. **Self-Hosted Relay**: Evaluate running a tiny NixOS `iroh-relay` fallback alongside n0 public relays.

## Primary Citations

- [Iroh Blog — `Iroh 1.0` Support Schedule (Jun 15, 2026)](https://www.iroh.computer/blog/v1)
