---
slug: p2panda-discovery-confidential-topic-sync
title: "p2panda-discovery Confidential Topic Discovery & p2panda-ffi (UniFFI) Bindings"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - p2panda-modular-p2p-auth-encryption-2025-2026.md
---

# `p2panda-discovery` Confidential Topic Discovery & `p2panda-ffi` (UniFFI) Bindings

## Starter Summary

Part of the [modular `p2panda` Rust workspace](p2panda-modular-p2p-auth-encryption-2025-2026.md), **`p2panda-discovery`** implements confidential topic and node discovery so peers can locate shared datasets without leaking plaintext topic IDs to observers, while **`p2panda-ffi`** exposes the high-level API via UniFFI.

## Key Questions for `r2` Promotion

1. **Metadata Privacy**: Inspect how `p2panda-discovery` prevents passive DHT/gossip observers from correlating peer IPs with topic membership.
2. **Android/Kotlin UniFFI Readiness**: Check whether `p2panda-ffi` builds cleanly with `cargo-ndk` + 16 KB page alignment.

## Primary Citations

- [GitHub — p2panda/p2panda](https://github.com/p2panda/p2panda)
