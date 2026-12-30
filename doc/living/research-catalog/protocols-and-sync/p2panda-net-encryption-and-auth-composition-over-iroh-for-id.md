---
slug: p2panda-net-encryption-and-auth-composition-over-iroh-for-id
title: "Composing p2panda-net, p2panda-encryption & p2panda-auth Over Iroh 1.0 for id"
category: protocols-and-sync
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - p2panda-modular-rust-p2p-stack-2026-iroh-endpoint-logsync-confidential-discovery-and-group-encryption-2026.md
---

# Composing `p2panda-net`, `p2panda-encryption` & `p2panda-auth` Over `Iroh 1.0` for `id`

## Starter Summary

Assesses pulling individual [`p2panda` crates (`p2panda-encryption` PCS/FS, `p2panda-auth`, `p2panda-discovery`)](p2panda-modular-rust-p2p-stack-2026-iroh-endpoint-logsync-confidential-discovery-and-group-encryption-2026.md) alongside `Iroh 1.0` without adopting a monolithic framework.

## Key Questions for `r2` Promotion

1. **Crate Pinning & `Iroh 1.0` Alignment**: Verify exact `p2panda-net` / `iroh` crate version alignment and pre-`1.0` API risk.
2. **CRDT Pairing**: Benchmark `p2panda-sync` + `p2panda-encryption` wrapping `Automerge 3` deltas vs. `Keyhive`.

## Primary Citations

- [GitHub — `p2panda/p2panda`](https://github.com/p2panda/p2panda)
