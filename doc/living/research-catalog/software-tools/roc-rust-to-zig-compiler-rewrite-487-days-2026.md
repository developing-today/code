---
slug: roc-rust-to-zig-compiler-rewrite-487-days-2026
title: "Roc's 487-Day Rust-to-Zig Compiler Rewrite (Jul–Dec 2026): Data-Oriented SoA, Arena Caching & Real Rebuild Numbers"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - roc-0-1-zig-compiler-platform-abi-for-roc-arcade.md
  - zig-014-to-016-io-interface-io-uring-gcd-no-ws2-32-2026.md
---

# `Roc`'s 487-Day Rust-to-Zig Compiler Rewrite (Jul–Dec 2026): Data-Oriented SoA, Arena Caching & Real Rebuild Numbers

## Summary

Richard Feldman's July 2026 post-mortem on rewriting the **Roc** compiler from Rust to Zig (**487 days**, **~300K LOC** rewritten; grown to **~464K LOC** targeting Roc `0.1.0`) demonstrates that the win was **architecture first, language second**: explicit arenas, **Struct-of-Arrays (SoA)** syntax tables, and **32-bit index-connected cached arrays** that reload from disk without reparsing—paired with important nuance behind the headline **35 ms** rebuild number.

## Architecture & Evolution

- **Why the Rewrite Happened**:
  - Originated from an architectural redesign to compile **closure captures without per-closure heap allocations**—which touched nearly every compiler pass anyway.
  - Zig naturally matched three data-oriented compiler idioms: (1) explicit **arena allocators** for phase-scoped tokens/AST/types, (2) **SoA data layouts** plus non-power-of-2 integers (`u7`, `u23`) and packed structs, and (3) **disk-reloadable index-connected arrays** avoiding reparsing unchanged modules.
- **Unpacking the Real Rebuild Benchmarks (Same Desktop, Parser Edit, Dec 2026 Analysis)**:
  - Old Rust compiler on **`Rust 1.85`**: **10.0 s** -> upgraded to **`Rust 1.97`**: **3.4 s**.
  - Zig rewrite at feature parity on **`Zig 0.16`**: **8.6 s** (non-incremental!).
  - Headline **`35 ms`** rebuild: measured on newer Roc code using an early **`Zig 0.17`** build with **incremental compilation in watch mode**.
- **Memory Safety Finding**:
  - Most memory-corruption bugs in the old Rust compiler were **miscompilations** (emitting wrong machine code), _not_ unsafe Rust host code—so switching to Zig did not increase memory-corruption bugs as feared.

## Design Trade-Offs & Failure Modes

- **Encapsulation Gap in Zig**: Zig lacks private struct fields, making it harder to enforce safe-wrapper invariants around unsafe code at compile time compared to Rust modules.
- **Rewrite Cost**: 487 days (~1.3 years) is only justifiable when a multi-pass architectural redesign is already mandatory.

## Cross-Platform, Wasm & Android Implications

- Roc compiles to native binaries and WebAssembly; Zig's bundled cross-compilation toolchain simplifies shipping Roc compiler binaries and platform hosts across Linux, macOS, Windows, and Wasm.

## Concrete Relevance to `developing-today/code`

- **ROC Arcade (`#28437`)**: Track **[Roc `0.1.0` (Zig compiler) platform/host ABI changes](roc-0-1-zig-compiler-platform-abi-for-roc-arcade.md)** and apply the SoA + 32-bit-index cache pattern in our own Rust/Zig tooling (`id-codec`).

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: 487-day duration, ~300K LOC rewritten (~464K LOC Zig by Jul 2026, targeting Roc `0.1.0`), closure-capture motivation, arenas/SoA/32-bit-index array caching, miscompilation vs. host-memory-safety observation, and full rebuild timing breakdown (`Rust 1.85` 10 s -> `Rust 1.97` 3.4 s, `Zig 0.16` 8.6 s, early `Zig 0.17` watch-mode incremental 35 ms) are verified from `developersdigest.tech` (Jul 16, 2026) and `medium.com/@highsongs2020` (Dec 7, 2026).

## Primary Citations

- [Developer's Digest — Roc's Rust-to-Zig Rewrite: 487 Days, 300K Lines, Real Data (Jul 16, 2026)](https://www.developersdigest.tech/blog/roc-rust-to-zig-rewrite-feldman)
- [Medium (SOVANNARO) — Rust vs. Zig for Compilers: Full Timing Breakdown (`Rust 1.85`/`1.97` vs. `Zig 0.16`/`0.17`, Dec 7, 2026)](https://medium.com/@highsongs2020/rust-vs-zig-for-compilers-what-rocs-rewrite-really-proves-ccabdd7afa40)
- [GOTO 2026 — Roc & Zig: A Compiler Rewrite Story (Anjana Vakil & Richard Feldman, May 11, 2026)](https://www.youtube.com/watch?v=XSXGf3oN2yU)
