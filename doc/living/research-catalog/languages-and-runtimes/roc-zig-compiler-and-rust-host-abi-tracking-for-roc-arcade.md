---
slug: roc-zig-compiler-and-rust-host-abi-tracking-for-roc-arcade
title: "Tracking Roc Zig-Compiler Milestones & Rust Host ABI Stability for ROC Arcade (#28437)"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - roc-lang-zig-compiler-rewrite-2025-2026-10x-codegen-shrink-canonical-ir-and-rust-host-split-2026.md
---

# Tracking `Roc` Zig-Compiler Milestones & Rust Host ABI Stability for `ROC Arcade` (`#28437`)

## Starter Summary

Tracks [`Roc`'s Zig compiler rewrite (`Canonical IR`, Issue `#9596` builtins) and Rust host separation](roc-lang-zig-compiler-rewrite-2025-2026-10x-codegen-shrink-canonical-ir-and-rust-host-split-2026.md) so `ROC Arcade` (`#28437`) keeps a rock-solid host/cartridge ABI.

## Key Questions for `r2` Promotion

1. **Builtin & Refcount Readiness**: Track completion of `match`, lambdas, refcounting, and `wasm32` output in the Zig compiler.
2. **Minimal C/Wasm Host ABI**: Keep the `ROC Arcade` host boundary narrow (`init`, `step`, `render_cmds`) so compiler upgrades are one-line flake bumps.

## Primary Citations

- [Asopi Tech — `Roc` Mid-2026 Zig Compiler Status](https://asopi.tech/en/blog/20260703_2/)
