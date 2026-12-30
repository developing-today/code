---
slug: roc-rust-to-zig-compiler-rewrite-487-days-35ms-incremental-and-zero-parse-cache-2026
title: "Roc's Rust-to-Zig Compiler Rewrite (Jul–Dec 2026): 487 Days, 464K LOC, 35 ms Incremental Rebuilds, Zero-Parse Index Caching & Honest Trade-Offs"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - roc-zig-compiler-zero-parse-cache-and-roc-arcade-abi.md
---

# `Roc`'s Rust-to-Zig Compiler Rewrite (Jul–Dec 2026): 487 Days, 464K LOC, `35 ms` Incremental Rebuilds, Zero-Parse Index Caching & Honest Trade-Offs

## Summary

Richard Feldman's **487-day ground-up rewrite of the `Roc` compiler from Rust to Zig** (~`300K` lines rewritten, now ~`464K` lines of Zig, targeting `Roc 0.1.0` / `v1` in late 2026) was driven by an architectural need—**lambda set resolution** (heap-free closures), explicit **arena allocators**, **struct-of-arrays (SoA)** data layouts, and **zero-parse 32-bit-index disk caching**—demonstrating that **data-oriented compiler design** plus **Zig `0.17` `-fincremental --watch` (`35 ms` incremental rebuilds)** drove the headline speedups rather than language syntax alone.

## Architecture & Evolution

- **Why Rewrite?**: Implementing heap-free closures ("lambda set resolution") required deep cross-stage compiler changes; moving to Zig made explicit per-pass arenas, non-power-of-2 integers (`u7`, `u23`), packed structs, and SoA tables the ecosystem default.
- **Zero-Parse Deserialization**: Unchanged Roc modules serialize as flat arrays linked by 32-bit indices that reload straight from disk without reparsing—yielding **`985 ms` cold / `98.6 ms` root edit / `115 ms` heavy-import edit** on a 66,000-line community graph-layout Roc project.
- **Nuanced Build-Time Reality (Dec 7, 2026 Analysis)**:
  - Old Rust compiler after a parser edit: **`10 s`** on Rust `1.85` -> **`3.4 s`** on Rust `1.97` (toolchain gains alone cut 66%!).
  - Zig rewrite at feature parity on Zig `0.16`: **`8.6 s`**.
  - Headline **`35 ms`** incremental rebuild: newer Roc code on early **Zig `0.17`** with `-fincremental --watch` (while Rust still won cold builds).
- **Memory-Safety Finding**: Most of Roc's historical memory corruption bugs were _miscompilations in generated output_ rather than unsafe compiler host code—a class of bug the Rust borrow checker cannot prevent.

## Design Trade-Offs & Failure Modes

- **What the Roc Team Misses from Rust**: Private struct field enforcement (harder to encapsulate `unsafe` invariants in Zig), automatic memory cleanup in tests (requiring explicit `defer`), parametric/ad-hoc polymorphism, dead-code warnings, and cross-release backward compatibility.

## Cross-Platform, Wasm & Android Implications

- `Roc` compiles to native binaries and WebAssembly; the Zig-based toolchain also unlocks Zig's cross-compilation story for Linux/macOS/Windows/Android/Wasm targets.

## Concrete Relevance to `developing-today/code`

- **`#28437` ROC Arcade & Nix**: Track **[`Roc`'s Zig compiler zero-parse cache & `#28437` ROC Arcade host ABI](roc-zig-compiler-zero-parse-cache-and-roc-arcade-abi.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: 487-day rewrite (~300K -> ~464K LOC), lambda set resolution motivation, zero-parse 32-bit-index caching, 66K-line Roc project timings (`985 ms` / `98.6 ms` / `115 ms`), nuanced compiler rebuild comparison (`10 s` Rust `1.85` / `3.4 s` Rust `1.97` / `8.6 s` Zig `0.16` / `35 ms` Zig `0.17` `-fincremental --watch`), and Rust-vs-Zig trade-offs are verified from `developersdigest.tech` (Jul 16, 2026), `medium.com` (Dec 7, 2026), and `gotopia.tech`.

## Primary Citations

- [Developer's Digest — `Roc`'s Rust-to-Zig Rewrite: 487 Days, 300K Lines, Real Data (Jul 16, 2026)](https://www.developersdigest.tech/blog/roc-rust-to-zig-rewrite-feldman)
- [Medium (Sovannaro) — Rust vs. Zig for Compilers: What `Roc`'s Rewrite Really Proves (Dec 7, 2026)](https://medium.com/@highsongs2020/rust-vs-zig-for-compilers-what-rocs-rewrite-really-proves-ccabdd7afa40)
- [Gotopia — `Roc` & `Zig`: A Compiler Rewrite Story (Richard Feldman & Anjana Vakil)](https://gotopia.tech/articles/442/roc-zig-a-compiler-rewrite-story)
