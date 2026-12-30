---
slug: roc-zig-compiler-zero-parse-cache-and-roc-arcade-abi
title: "Tracking Roc's Zig Compiler Zero-Parse Cache & Host ABI Impact on #28437 ROC Arcade"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - roc-rust-to-zig-compiler-rewrite-487-days-35ms-incremental-and-zero-parse-cache-2026.md
---

# Tracking `Roc`'s Zig Compiler Zero-Parse Cache & Host ABI Impact on `#28437` ROC Arcade

## Starter Summary

Tracks [`Roc`'s Zig compiler rewrite (`98.6 ms` incremental rebuilds, zero-parse index cache, late-2026 `0.1.0`/`v1` target)](roc-rust-to-zig-compiler-rewrite-487-days-35ms-incremental-and-zero-parse-cache-2026.md) for `#28437` ROC Arcade platform/host ABI stability and Nix packaging.

## Key Questions for `r2` Promotion

1. **Platform Host ABI**: Verify whether `Roc 0.1.0` changes C-ABI / Wasm host-call conventions for `#28437` cartridges.
2. **Nix Flake Pinning**: Package the Zig-based `roc` CLI cleanly in the Cloudflare Nix binary cache.

## Primary Citations

- [Developer's Digest — `Roc`'s Rust-to-Zig Rewrite (Jul 16, 2026)](https://www.developersdigest.tech/blog/roc-rust-to-zig-rewrite-feldman)
