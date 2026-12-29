---
slug: nix-rust-linker-audit-rust-lld-mold-wild
title: "Auditing developing-today/code Nix & Cargo Linker Flags (rust-lld vs. mold vs. Wild)"
category: software-tools
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - mold-3-rust-rewrite-vs-wild-vs-rust-lld-190-linking-2026.md
---

# Auditing `developing-today/code` Nix & Cargo Linker Flags (`rust-lld` vs. `mold` vs. `Wild`)

## Starter Summary

Applies [2026 Linux linker findings (`rust-lld` default in `Rust 1.90`, `mold`, `Wild`, and the `-C linker=clang` fallback trap)](mold-3-rust-rewrite-vs-wild-vs-rust-lld-190-linking-2026.md) to verify our workspace's Nix and Cargo linker setup via `readelf`.

## Key Questions for `r2` Promotion

1. **Binary Signature Audit**: Check `.comment` sections of workspace Linux binaries to confirm `rust-lld`/`mold` (never GNU `ld`).
2. **Threadripper Build Fleet**: Measure `mold` vs. `rust-lld` on multi-crate test/debug builds on our homelab Threadripper cluster.

## Primary Citations

- [Efrain Garay — `Wild` vs. `mold` vs. `rust-lld` (Sep 18, 2026)](https://efraingaray.com/en/blog/wild-vs-mold-rust/)
