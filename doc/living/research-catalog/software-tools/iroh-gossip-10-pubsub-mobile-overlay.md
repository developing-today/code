---
slug: iroh-gossip-10-pubsub-mobile-overlay
title: "iroh-gossip Road to 1.0 (Nov 2026): Phone-Friendly P2P Pub/Sub Overlays"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - iroh-10-to-14-quic-multipath-blobs-security-2026.md
---

# `iroh-gossip` Road to `1.0` (Nov 2026): Phone-Friendly P2P Pub/Sub Overlays

## Starter Summary

Layered on [`iroh` QUIC endpoints](iroh-10-to-14-quic-multipath-blobs-security-2026.md), **`iroh-gossip`** builds scalable P2P publish-subscribe overlay networks sized for mobile phone battery/memory budgets, with a November 2026 release paving the road to `1.0`.

## Key Questions for `r2` Promotion

1. **Mobile Battery & Churn**: Measure `iroh-gossip` background keepalive and peer-churn overhead on Android when switching Wi-Fi <-> 5G.
2. **Topic AuthZ**: Document how `iroh-gossip` prevents unauthorized peers from flooding a shared topic without an explicit relay gatekeeper.

## Primary Citations

- [Iroh Blog — A New `iroh-gossip` Release and the Road to 1.0 (Nov 2, 2026)](https://www.iroh.computer/blog)
