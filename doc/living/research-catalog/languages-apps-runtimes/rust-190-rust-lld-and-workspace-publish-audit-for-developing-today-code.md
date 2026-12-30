---
slug: rust-190-rust-lld-and-workspace-publish-audit-for-developing-today-code
title: "Auditing Rust 1.90+ Default rust-lld Linker & Nix stdenv Interaction in developing-today/code"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md
---

# Auditing `Rust 1.90+` Default `rust-lld` Linker & Nix `stdenv` Interaction in `developing-today/code`

## Starter Summary

Applies [`Rust 1.90`–`1.92`'s default `rust-lld` linker on `x86_64-unknown-linux-gnu` and `cargo publish --workspace`](rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md) to our Linux CI and Nix dev-shells.

## Key Questions for `r2` Promotion

1. **Link-Time Benchmark**: Measure `developing-today/code` incremental debug link time with default `rust-lld` vs. `mold`.
2. **Nix Compatibility**: Verify no Nix linker-wrapper flags break without `-Clinker-features=-lld`.

## Primary Citations

- [Rust Blog — Announcing `Rust 1.90.0`](https://blog.rust-lang.org/2025/09/18/Rust-1.90.0/)
