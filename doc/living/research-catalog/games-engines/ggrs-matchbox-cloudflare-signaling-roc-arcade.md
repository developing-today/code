---
slug: ggrs-matchbox-cloudflare-signaling-roc-arcade
title: "Deploying a Matchbox WebRTC Signaling Server on Cloudflare Workers Durable Objects for GGRS Netplay"
category: games-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - ggrs-matchbox-rust-webrtc-rollback-netcode-wasm-2026.md
---

# Deploying a `Matchbox` WebRTC Signaling Server on Cloudflare Workers Durable Objects for `GGRS` Netplay

## Starter Summary

Explores hosting the WebSocket signaling room for [`GGRS` + `Matchbox` WebRTC rollback netplay](ggrs-matchbox-rust-webrtc-rollback-netcode-wasm-2026.md) on **Cloudflare Workers Durable Objects** (with WebSocket Hibernation) + Cloudflare Calls TURN fallback for zero-ops arcade matchmaking.

## Key Questions for `r2` Promotion

1. **Protocol Compatibility**: Map `matchbox_socket`'s WebSocket room signaling JSON messages onto a minimal Rust/TS Durable Object.
2. **TURN Relay Budget**: Quantify Cloudflare Calls TURN bandwidth fallback rates for symmetric-NAT / 5G mobile players.

## Primary Citations

- [GitHub — `openkumite/openkumite`](https://github.com/openkumite/openkumite)
