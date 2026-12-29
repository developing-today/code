---
slug: willow25-meadowcap-vs-p2panda-auth-for-id
title: "Comparing Willow'25 (Meadowcap + LCMUX) vs. p2panda-auth for id Capability Sync"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - willow-protocol-meadowcap-final-confidential-sync-lcmux-and-willow25-2026.md
---

# Comparing `Willow'25` (`Meadowcap` + `LCMUX`) vs. `p2panda-auth` for `id` Capability Sync

## Starter Summary

Compares [`Willow'25`'s finalized `Meadowcap` capability chains + `LCMUX`](willow-protocol-meadowcap-final-confidential-sync-lcmux-and-willow25-2026.md) against `p2panda-auth` and Automerge `Keyhive` for `id`'s local-first authorization and partial sync.

## Key Questions for `r2` Promotion

1. **Delegation vs. Revocation**: Compare `Meadowcap`'s capability chains (no central revocation list) with `p2panda-auth`'s convergent revocation CRDT.
2. **3D Indexing Cost**: Evaluate `willow25::PersistentStore` indexing overhead on SQLite/RocksDB.

## Primary Citations

- [Willow Protocol — `Meadowcap` (`Final`, Nov 21, 2025)](https://willowprotocol.org/specs/meadowcap/)
