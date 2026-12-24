---
slug: iroh-090-blobs-irpc-webtransport-2026
title: "Iroh 0.90 Canary Series, iroh-blobs irpc Rewrite & web-transport-iroh Status (2025–2026)"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - nats-211-212-jetstream-ttl-atomic-counters-2026.md
---

# Iroh `0.90` Canary Series, `iroh-blobs` `irpc` Rewrite & `web-transport-iroh` Status (2025–2026)

## Starter Summary

Leading toward Iroh `1.0`, `n0-computer` shipped the **`0.90` canary series** (`iroh`, `iroh-blobs`, `iroh-gossip`) with a complete rewrite of `iroh-blobs`'s filesystem/in-memory stores around a unified **`irpc`** client API (grouped into tags, remote, multi-peer download, and store sub-APIs) and standalone **`iroh doctor` CLI** diagnostics, while archiving `n0-computer/web-transport-iroh` on March 31, 2026.

## Key Questions for `r2` Promotion

1. **Iroh `1.0` Current Release Status**: Confirm exact `1.0` milestone status and whether WebTransport-over-Iroh moved into another crate or core `iroh` after `web-transport-iroh` was archived in March 2026.
2. **BLAKE3 Bao Multi-Peer Streaming**: Benchmark `iroh-blobs 0.9x+` `irpc` overhead for Nix binary cache / ROC Arcade asset distribution.

## Primary Citations

- [iroh-blobs v0.90 — The Upgrade Guide](https://www.iroh.computer/blog/iroh-blobs-0-90-changes)
- [iroh 1.0 Roadmap (Updated Feb 9, 2026)](https://www.iroh.computer/roadmap)
- [n0-computer/web-transport-iroh (Archived Mar 31, 2026)](https://github.com/n0-computer/web-transport-iroh)
