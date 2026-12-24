---
slug: roc-0-1-zig-compiler-platform-abi-for-roc-arcade
title: "Evaluating Roc 0.1.0 (Zig Compiler) Platform/Host ABI for #28437 ROC Arcade"
category: software-tools
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - roc-rust-to-zig-compiler-rewrite-487-days-2026.md
---

# Evaluating **Roc `0.1.0`** (Zig Compiler) Platform/Host ABI for `#28437` ROC Arcade

## Starter Summary

Tracks the platform/host ABI, closure-capture codegen, and Wasm target output of [Roc's new Zig compiler targeting `0.1.0`](roc-rust-to-zig-compiler-rewrite-487-days-2026.md) for `#28437` ROC Arcade cartridges.

## Key Questions for `r2` Promotion

1. **Host-App ABI Stability**: Document how Roc `0.1.0` exchanges refcounted values, effects, and memory allocators with Rust/Zig hosts.
2. **Incremental Wasm Dev Loop**: Measure edit-to-playable-frame latency on Roc `0.1.0` + Zig `0.17` watch mode.

## Primary Citations

- [Developer's Digest — Roc's Rust-to-Zig Rewrite (Jul 16, 2026)](https://www.developersdigest.tech/blog/roc-rust-to-zig-rewrite-feldman)
