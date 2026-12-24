---
slug: iroh-1-4-blobs-irpc-for-id-sync-transport
title: "Adopting iroh 1.4 + irpc 1.0 + iroh-blobs for id Peer-to-Peer Sync & Verified Artifact Streaming"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - iroh-1-0-to-1-4-noq-quic-blake3-verified-streaming-irpc-2026.md
---

# Adopting `iroh 1.4` + `irpc 1.0` + `iroh-blobs` for `id` Peer-to-Peer Sync & Verified Artifact Streaming

## Starter Summary

Applies [`iroh 1.4`, `irpc 1.0`, and `iroh-blobs` BLAKE3 verified streaming](iroh-1-0-to-1-4-noq-quic-blake3-verified-streaming-irpc-2026.md) to `id`'s peer-to-peer sync layer and self-hosted `iroh-relay` deployment on NixOS/`fleet`.

## Key Questions for `r2` Promotion

1. **ALPN AuthZ Hardening**: Enforce capability/allowlist checks on incoming `iroh-blobs` / `irpc` streams so unauthorized peers cannot push blobs.
2. **Self-Hosted `iroh-relay` on Nix**: Package `iroh-relay` behind Cloudflare/Tailscale with TLS and metrics.

## Primary Citations

- [Iroh Blog — The Road to `iroh 1.0` (Jul 9, 2026)](https://www.iroh.computer/blog/the-road-to-iroh-1-0)
