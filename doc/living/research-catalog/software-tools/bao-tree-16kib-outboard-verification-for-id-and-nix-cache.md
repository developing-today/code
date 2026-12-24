---
slug: bao-tree-16kib-outboard-verification-for-id-and-nix-cache
title: "Applying bao-tree 16 KiB Outboards to id Blobs & Cloudflare R2 Nix Binary Cache Verification"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - blake3-hazmat-api-and-bao-tree-verified-streaming-outboards-2026.md
---

# Applying `bao-tree` `16 KiB` Outboards to `id` Blobs & Cloudflare R2 Nix Binary Cache Verification

## Starter Summary

Applies [`BLAKE3` `hazmat` + `bao-tree` `16 KiB` chunk-group outboards](blake3-hazmat-api-and-bao-tree-verified-streaming-outboards-2026.md) to verify streamed `id` blobs and large Nix `.nar` artifacts on Cloudflare R2 within `<= 16 KiB` of corruption.

## Key Questions for `r2` Promotion

1. **Outboard Overhead**: Measure `16 KiB` vs. `64 KiB` outboard byte overhead across typical `#28437` game assets and Nix NARs.
2. **Range Streaming**: Test HTTP `Range` + `bao-tree` verified partial reads from Cloudflare R2.

## Primary Citations

- [Iroh Blog — Blob Store Design Challenges (Mar 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
