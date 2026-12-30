---
slug: roc-arcade-ggrs-matchbox-webrtc-rollback-netplay-spec
title: "Specifying GGRS + Matchbox WebRTC Rollback Netplay for Pure-Roc Arcade Cartridges (#28437)"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - ggrs-and-matchbox-deterministic-rollback-netcode-over-webrtc-for-rust-and-wasm-2026.md
---

# Specifying `GGRS` + `Matchbox` WebRTC Rollback Netplay for Pure-Roc Arcade Cartridges (`#28437`)

## Starter Summary

Applies [`GGRS` + `Matchbox` WebRTC full-mesh rollback netcode](ggrs-and-matchbox-deterministic-rollback-netcode-over-webrtc-for-rust-and-wasm-2026.md) to 2-player browser + native online play in `ROC Arcade` (`#28437`).

## Key Questions for `r2` Promotion

1. **Snapshot Serialization**: Benchmark per-frame Roc `Model` snapshot + `BLAKE3` desync-checksum overhead at `60 Hz`.
2. **Signaling Hosting**: Evaluate running `matchbox_server` on Cloudflare Durable Objects WebSockets vs. homelab/GCP.

## Primary Citations

- [GitHub — `openkumite/openkumite`](https://github.com/openkumite/openkumite)
