---
slug: p2panda-auth-pull-vs-read-separation-for-id-relay-nodes
title: "Applying p2panda-auth Pull-vs-Read Separation to Untrusted id Relay & Replication Nodes"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - p2panda-modular-rust-local-first-stack-p2panda-auth-encryption-and-uniffi-2026.md
---

# Applying `p2panda-auth` Pull-vs-Read Separation to Untrusted `id` Relay & Replication Nodes

## Starter Summary

Explores borrowing [`p2panda-auth`'s separation of `pull` (replicate) and `read` (decrypt) capabilities](p2panda-modular-rust-local-first-stack-p2panda-auth-encryption-and-uniffi-2026.md) so `id` helper nodes can cache and forward encrypted blobs without decryption keys.

## Key Questions for `r2` Promotion

1. **Audit Status**: Check completion of Radically Open Security's audit of `p2panda-encryption` and `v1.0.0` stabilization.
2. **Comparison**: Compare `p2panda-auth` + `p2panda-encryption` against `Keyhive 0.6` (`Beelay`) for `id`.

## Primary Citations

- [`p2panda` Blog — Access Control in Decentralised Systems (Jul 28 / Sep 2, 2025)](https://p2panda.org/2025/07/28/access-control.html)
