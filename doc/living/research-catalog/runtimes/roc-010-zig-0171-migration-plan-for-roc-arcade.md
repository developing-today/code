---
slug: roc-010-zig-0171-migration-plan-for-roc-arcade
title: "Migrating #28437 ROC Arcade & developing-today/code Tooling to Roc 0.1.0 (Zig 0.17.1)"
category: runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - roc-010-rust-to-zig-rewrite-487-days-35ms-incremental-and-soa-arenas-2026.md
---

# Migrating `#28437` ROC Arcade & `developing-today/code` Tooling to `Roc 0.1.0` (`Zig 0.17.1`)

## Starter Summary

Plans adoption of [`Roc 0.1.0` (Zig compiler, `Zig 0.17.1` min)](roc-010-rust-to-zig-rewrite-487-days-35ms-incremental-and-soa-arenas-2026.md) for `#28437` ROC Arcade cartridges and Nix flake pinning.

## Key Questions for `r2` Promotion

1. **Syntax & Platform Diff**: Audit existing `.roc` files against `Builtin.roc` and `all_syntax_test.roc`.
2. **Nix Flake Pinning**: Pin `Zig 0.17.1` + `Roc 0.1.0` in the Cloudflare Nix binary cache.

## Primary Citations

- [Medium — `Roc 0.1.0` Rust-to-Zig Rewrite Analysis (Dec 7, 2026)](https://medium.com/@highsongs2020/rust-vs-zig-for-compilers-what-rocs-rewrite-really-proves-ccabdd7afa40)
