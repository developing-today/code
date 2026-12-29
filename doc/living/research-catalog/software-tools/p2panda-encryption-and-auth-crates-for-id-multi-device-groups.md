---
slug: p2panda-encryption-and-auth-crates-for-id-multi-device-groups
title: "Evaluating p2panda-encryption & p2panda-auth Crates Over Iroh for id Multi-Device Groups"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - p2panda-modular-rust-crates-iroh-net-encryption-and-auth-2026.md
---

# Evaluating `p2panda-encryption` & `p2panda-auth` Crates Over `Iroh` for `id` Multi-Device Groups

## Starter Summary

Evaluates composing [`p2panda-encryption` (PCS/FS) and `p2panda-auth` (per-member permissions) over `Iroh`](p2panda-modular-rust-crates-iroh-net-encryption-and-auth-2026.md) for `id` multi-device workspaces.

## Key Questions for `r2` Promotion

1. **`Iroh 1.0` Compatibility**: Verify whether `p2panda-net` tracks `Iroh 1.0` or if `p2panda-encryption`/`p2panda-auth` should be used standalone above `id`'s own `Iroh` transport.
2. **Pre-1.0 Churn**: Check wire-format stability for persisted group state.

## Primary Citations

- [GitHub — `p2panda/p2panda`](https://github.com/p2panda/p2panda)
