---
slug: rust-lld-and-workspace-ci-tuning-for-developing-today
title: "Tuning rust-lld Parallelism & Rust 1.94+ array_windows in developing-today/code CI"
category: languages
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - rust-190-to-1100-lld-default-linker-array-windows-cranelift-2026.md
---

# Tuning `rust-lld` Parallelism & `Rust 1.94+` `array_windows` in `developing-today/code` CI

## Starter Summary

Applies [`Rust 1.90`–`1.100` linker and slice-iteration improvements](rust-190-to-1100-lld-default-linker-array-windows-cranelift-2026.md) to `developing-today/code`'s Rust workspace and Nix CI runners.

## Key Questions for `r2` Promotion

1. **Runner Memory Headroom**: Verify whether `rust-lld` parallel linking needs thread caps or opt-out (`-C linker-features=-lld`) on smaller CI runners.
2. **Codec Hot Loops**: Identify `windows(N)` loops in `id-codec` and protocol parsers eligible for bounds-check-free `array_windows::<N>()`.

## Primary Citations

- [Rust Blog — `rust-lld` Default on `1.90.0` (Sep 1, 2025)](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/)
