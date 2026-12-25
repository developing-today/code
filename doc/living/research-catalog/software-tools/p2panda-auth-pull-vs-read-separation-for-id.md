---
slug: p2panda-auth-pull-vs-read-separation-for-id
title: "Evaluating p2panda-auth Pull-Only Replication vs. Decrypt-Read Separation for id"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - p2panda-modular-stack-auth-crdt-and-group-encryption-2026.md
---

# Evaluating `p2panda-auth` Pull-Only Replication vs. Decrypt-Read Separation for `id`

## Starter Summary

Evaluates [`p2panda-auth`'s pull-access vs. decrypt-read split](p2panda-modular-stack-auth-crdt-and-group-encryption-2026.md) so untrusted Cloudflare/homelab mirrors can replicate encrypted `id` blobs/logs without holding read keys.

## Key Questions for `r2` Promotion

1. **`p2panda-auth` vs. `Keyhive`**: Compare offline concurrent-revocation semantics and PCS overhead.
2. **API Stability**: Track `p2panda` `v1.0.0` stabilization before taking a direct crate dependency.

## Primary Citations

- [p2panda Blog — Access Control in Decentralised Systems (Jul 28, 2025)](https://p2panda.org/2025/07/28/access-control.html)
