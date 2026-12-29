---
slug: p2panda-encryption-and-auth-integration-over-iroh-for-id
title: "Prototyping p2panda-encryption & p2panda-auth over Iroh for id Multi-Device Group Sync"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - p2panda-2026-modular-rust-local-first-stack-over-iroh-actor-supervision-confidential-discovery-group-encryption-and-auth-2026.md
---

# Prototyping `p2panda-encryption` & `p2panda-auth` over `Iroh` for `id` Multi-Device Group Sync

## Starter Summary

Applies [`p2panda`'s modular `p2panda-encryption` (post-compromise security) and `p2panda-auth` crates over `Iroh`](p2panda-2026-modular-rust-local-first-stack-over-iroh-actor-supervision-confidential-discovery-group-encryption-and-auth-2026.md) to `id`'s encrypted group sync.

## Key Questions for `r2` Promotion

1. **Crate Isolation**: Verify `p2panda-encryption` + `p2panda-auth` can be consumed independently of `p2panda-net` while tracking pre-`1.0` API changes.
2. **Key Rotation**: Measure group member removal / post-compromise key-rotation latency across 10+ devices.

## Primary Citations

- [GitHub — `p2panda/p2panda`](https://github.com/p2panda/p2panda)
