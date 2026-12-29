---
slug: roc-010-rust-to-zig-rewrite-487-days-35ms-incremental-and-soa-arenas-2026
title: "Roc 0.1.0 & the Rust-to-Zig Compiler Rewrite (Jul–Dec 2026): 487 Days, 35 ms vs. 3.4 s Incremental Rebuilds, SoA Arenas & Zig 0.17.1"
category: runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - roc-010-zig-0171-migration-plan-for-roc-arcade.md
---

# `Roc 0.1.0` & the Rust-to-Zig Compiler Rewrite (Jul–Dec 2026): 487 Days, `35 ms` vs. `3.4 s` Incremental Rebuilds, SoA Arenas & `Zig 0.17.1`

## Summary

After **487 days** rewriting ~300K lines of Rust into ~464K lines of Zig, the **Roc** team shipped **`Roc 0.1.0`** in November 2026 (minimum build toolchain: **`Zig 0.17.1`**). Controlled benchmarks show the headline **`35 ms`** incremental rebuild (`Zig 0.17.0` `-fincremental` watch mode) vs. **`3.4 s`** (`Rust 1.97.0`, down from `10 s` on `Rust 1.85`) and **`8.6 s`** (`Zig 0.16.0` at parity)—proving that **architecture** (explicit arenas, Struct-of-Arrays layouts, and 32-bit-indexed reloadable module caches) and **toolchain version** drove the win far more than language syntax alone.

## Architecture & Evolution

- **Why Rewrite?**: Triggered by an architectural closure-compilation redesign (avoiding per-closure heap allocations) that required touching most compiler stages anyway.
- **Data-Oriented Compiler Design**:
  - **Explicit Allocators & Arenas**: Compiler phases allocate short-lived tokens, syntax nodes, and types in lifetime-scoped arenas freed in bulk.
  - **Struct-of-Arrays (SoA) & Non-Power-of-2 Ints**: Tightly packed fields (`u7`, `u23`, packed structs) let passes scan only relevant arrays without cache pollution.
  - **Index-Based Reloadable Caches**: Structures are stored as arrays linked by 32-bit indices so unchanged modules reload from disk without re-parsing.
- **Controlled Incremental Rebuild Measurements (Same Desktop)**:
  - Old Rust compiler on `Rust 1.85`: **`10 s`**.
  - Old Rust compiler on `Rust 1.97.0`: **`3.4 s`**.
  - Zig rewrite at feature parity on `Zig 0.16.0`: **`8.6 s`**.
  - Newer Zig rewrite on `Zig 0.17.0` + `-fincremental` watch mode: **`35 ms`** (cold builds still favored Rust).

## Design Trade-Offs & Failure Modes

- **Memory Safety Reality**: Most historical Roc memory-corruption bugs came from miscompilation (bad generated code), which Rust's borrow checker cannot prevent; however, Zig's lack of private fields makes encapsulating `unsafe` invariants harder.
- **Experimental `-fincremental` Caveat**: The `35 ms` figure depends on Zig `0.17` `-fincremental` watch mode, which still carries stabilization bugs.
- **Docs Lag**: Much of `roc-lang.org` still reflects the legacy Rust compiler; `Builtin.roc` and `all_syntax_test.roc` (plus `basic-cli`'s `migrate-zig-compiler` branch) are the canonical 2026 syntax references.

## Cross-Platform, Wasm & Android Implications

- Zig's integrated cross-compilation toolchain simplifies targeting Linux, macOS, Windows, Android, and Wasm platforms from one Nix flake—critical for `#28437` ROC Arcade.

## Concrete Relevance to `developing-today/code`

- **`Roc` & `#28437` ROC Arcade**: Draft a **[`Roc 0.1.0` (`Zig 0.17.1`) migration plan for `#28437` ROC Arcade & `developing-today/code` tooling](roc-010-zig-0171-migration-plan-for-roc-arcade.md)**, verifying against `Builtin.roc` and `all_syntax_test.roc`.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: 487-day rewrite (~300K -> ~464K lines), `Roc 0.1.0` (Nov 2026, `Zig 0.17.1` min), incremental timings (`10 s` Rust `1.85` -> `3.4 s` Rust `1.97.0`; `8.6 s` Zig `0.16.0`; `35 ms` Zig `0.17.0` `-fincremental` watch mode), Rust winning cold builds, SoA + 32-bit index caches, and `roc-lang.org` docs lagging the Zig compiler are verified from `developersdigest.tech` (Jul 16, 2026), `medium.com` (Dec 7, 2026), and `github.com/rickhull/roc-init`.

## Primary Citations

- [Developer's Digest — Roc's Rust-to-Zig Rewrite: 487 Days, 300K Lines, Real Data (Jul 16, 2026)](https://www.developersdigest.tech/blog/roc-rust-to-zig-rewrite-feldman)
- [Medium — Rust vs. Zig for Compilers: What Roc's `0.1.0` Rewrite Really Proves (Dec 7, 2026)](https://medium.com/@highsongs2020/rust-vs-zig-for-compilers-what-rocs-rewrite-really-proves-ccabdd7afa40)
- [GitHub — `rickhull/roc-init` (New Zig Roc Compiler QuickStart, `Builtin.roc` & `migrate-zig-compiler`)](https://github.com/rickhull/roc-init)
