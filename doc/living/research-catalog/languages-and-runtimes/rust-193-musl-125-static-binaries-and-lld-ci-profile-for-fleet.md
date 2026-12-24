---
slug: rust-193-musl-125-static-binaries-and-lld-ci-profile-for-fleet
title: "Standardizing Rust 1.93+ (musl 1.2.5 + rust-lld + mimalloc) Static Binaries & CI Profiles for Fleet & Launchpad"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - rust-190-to-193-sep-2025-to-jan-2026-default-lld-workspace-publish-musl-125-and-tls-global-allocators-2026.md
---

# Standardizing `Rust 1.93+` (`musl 1.2.5` + `rust-lld` + `mimalloc`) Static Binaries & CI Profiles for `Fleet` & `Launchpad`

## Starter Summary

Adopts [`Rust 1.90`–`1.93` default `rust-lld`, `musl 1.2.5` DNS fixes, and TLS-safe global allocators](rust-190-to-193-sep-2025-to-jan-2026-default-lld-workspace-publish-musl-125-and-tls-global-allocators-2026.md) for scratch-container `Fleet` and `Launchpad` builds.

## Key Questions for `r2` Promotion

1. **`libc >= 0.2.146` Audit**: Confirm no workspace crate pins an older `libc` incompatible with `musl 1.2.5`.
2. **Allocator Benchmark**: Compare `musl 1.2.5` `mallocng` vs. `mimalloc` under multi-core `Launchpad` HTTP load.

## Primary Citations

- [Rust Blog — Announcing `Rust 1.93.0`](https://blog.rust-lang.org/2026/01/22/Rust-1.93.0/)
