---
slug: ggrs-matchbox-webrtc-rollback-netplay-for-roc-arcade
title: "Prototyping GGRS + Matchbox WebRTC Rollback Netplay for #28437 ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - ggrs-and-matchbox-rust-wasm-deterministic-rollback-netcode-over-webrtc-2026.md
---

# Prototyping `GGRS` + `Matchbox` `WebRTC` Rollback Netplay for `#28437` ROC Arcade

## Starter Summary

Explores hosting [`GGRS` + `Matchbox` WebRTC rollback netcode](ggrs-and-matchbox-rust-wasm-deterministic-rollback-netcode-over-webrtc-2026.md) (with Cloudflare Durable Objects or self-hosted `matchbox_server` signaling) for 2–4 player `#28437` ROC Arcade games.

## Key Questions for `r2` Promotion

1. **Pure Roc `Model` Determinism**: Verify integer/fixed-point `step(Model, Inputs) -> Model` produces bit-identical state hashes across x86-64, ARM64, and Wasm.
2. **Signaling on Cloudflare**: Compare `matchbox_server` vs. a tiny Cloudflare Workers Durable Object WebSocket signaling shim.

## Primary Citations

- [Johan Helsing — Extreme Bevy (`GGRS` + `Matchbox`)](https://johanhelsing.studio/posts/extreme-bevy)
