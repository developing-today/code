---
slug: bao-tree-post-order-outboards-for-id-and-nix-cache
title: "Evaluating bao-tree Post-Order Outboards & Multi-Range Verified Streaming for id & Nix Cache"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - blake3-182-and-bao-tree-verified-streaming-chunk-groups-2026.md
---

# Evaluating `bao-tree` Post-Order Outboards & Multi-Range Verified Streaming for `id` & Nix Cache

## Starter Summary

Evaluates [`bao-tree`'s chunk groups, multi-range queries, and post-order outboards](blake3-182-and-bao-tree-verified-streaming-chunk-groups-2026.md) for append-only `id` blob logs and verified partial NAR fetches from the Cloudflare Nix binary cache.

## Key Questions for `r2` Promotion

1. **Optimal `BlockSize`**: Benchmark chunk-group sizes (`4 KiB`–`64 KiB`) for outboard overhead vs. random-read verification cost.
2. **Domain Separation**: Use `keyed_hash_subtree` to separate `id` blob namespaces from generic content hashes.

## Primary Citations

- [GitHub — `n0-computer/bao-tree`](https://github.com/n0-computer/bao-tree)
