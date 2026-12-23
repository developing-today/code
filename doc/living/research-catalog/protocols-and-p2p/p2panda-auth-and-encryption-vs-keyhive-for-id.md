---
slug: p2panda-auth-and-encryption-vs-keyhive-for-id
title: "Comparing p2panda-auth + p2panda-encryption vs. Keyhive (BeeKEM) for Multi-Device Groups in id"
category: protocols-and-p2p
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - p2panda-modular-rust-stack-2025-2026-p2panda-auth-access-control-crdt-p2panda-encryption-iroh-and-post-internet-broadcast-2026.md
---

# Comparing `p2panda-auth` + `p2panda-encryption` vs. `Keyhive` (`BeeKEM`) for Multi-Device Groups in `id`

## Starter Summary

Compares [`p2panda-auth` (convergent Access Control CRDT) + `p2panda-encryption` (PCS/FS)](p2panda-modular-rust-stack-2025-2026-p2panda-auth-access-control-crdt-p2panda-encryption-iroh-and-post-internet-broadcast-2026.md) against `Keyhive` (`BeeKEM`) for `id`'s offline-first encrypted groups.

## Key Questions for `r2` Promotion

1. **Concurrent Revocation Semantics**: Compare concurrent admin removal and key rotation behavior under long partitions.
2. **Pre-`1.0` Churn Risk**: Assess API stability and `Iroh 1.0` compatibility across both stacks.

## Primary Citations

- [GitHub — `p2panda/p2panda`](https://github.com/p2panda/p2panda)
