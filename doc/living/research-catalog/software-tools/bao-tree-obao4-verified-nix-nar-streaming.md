---
slug: bao-tree-obao4-verified-nix-nar-streaming
title: "Using bao-tree (.obao4 16 KiB Outboards) for Resumable Verified Nix NAR & Large-Asset Streaming"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - blake3-bao-tree-outboard-16kib-chunk-groups-verified-streaming.md
---

# Using `bao-tree` (`.obao4` 16 KiB Outboards) for Resumable Verified Nix NAR & Large-Asset Streaming

## Starter Summary

Applies [`bao-tree`'s `.obao4` 16 KiB outboard and crash-safe bitfield pattern](blake3-bao-tree-outboard-16kib-chunk-groups-verified-streaming.md) to Cloudflare R2 / `fleet` binary-cache and large ML-weight distribution.

## Key Questions for `r2` Promotion

1. **HTTP Range + Outboard Sidecar**: Quantify overhead of storing `.obao4` sidecars alongside zstd-compressed Nix NARs on Cloudflare R2.
2. **Bitfield Recovery**: Define fast partial-resume verification when a homelab node reboots mid-download.

## Primary Citations

- [Iroh Engineering — Blob Store Design Challenges (Mar 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
