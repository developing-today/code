---
slug: roc-zig-compiler-and-rust-host-abi-matrix-for-roc-arcade
title: "Roc Zig-Compiler & Rust-Host ABI Compatibility Matrix for ROC Arcade (#28437)"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - roc-zig-compiler-rewrite-2026-10x-codegen-shrink-canonical-ir-and-rust-host-model-2026.md
---

# `Roc` Zig-Compiler & Rust-Host ABI Compatibility Matrix for `ROC Arcade` (`#28437`)

## Starter Summary

Tracks [`Roc`'s Zig compiler rewrite (`|a, b|` lambdas, Canonical IR, Rust host split)](roc-zig-compiler-rewrite-2026-10x-codegen-shrink-canonical-ir-and-rust-host-model-2026.md) against `ROC Arcade` (`#28437`) Nix pins and platform host ABI contracts.

## Key Questions for `r2` Promotion

1. **Builtin & Refcount Parity**: Track upstream `#9596` and refcounting readiness before switching `doc/roc-arcade-program/` builds to the Zig compiler.
2. **Flat Host ABI**: Standardize the C/Wasm struct boundary between pure-Roc game state and Rust/Bevy/Wasm hosts.

## Primary Citations

- [Asopi Tech — `Roc` Mid-2026 Status](https://asopi.tech/en/blog/20260703_2/)
