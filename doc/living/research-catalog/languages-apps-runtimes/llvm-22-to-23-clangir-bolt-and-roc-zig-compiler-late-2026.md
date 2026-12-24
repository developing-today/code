# Roc 0.1.0 (Nov 30, 2026) and LLVM 23 / `lld 23` / `rustc` PGO-BOLT Performance Engineering (Late 2026)

- **Slug**: `llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b052`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Roc Compiler Zig Rewrite (2025-2026): 89–92% Zig Codebase & Wasm Playground](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md)
  - [Cargo PGO & LLVM BOLT for Rust (2025-2026)](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
  - [Zig 0.16.0 (2026): Io Interface, New ELF Linker & LLVM 21](./zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md)
  - [Starter: LLVM 23 & Roc 0.1.0 ABI Milestones for ROC Arcade](./llvm-23-and-roc-zig-compiler-abi-milestones-for-roc-arcade.md)

## Executive Summary

Late 2026 delivered two foundational toolchain milestones for `developing-today/code`:

1. **`Roc 0.1.0` Officially Shipped (November 30, 2026)** ([Roc 0.1.0 Release Tag](https://github.com/roc-lang/roc/releases/tag/0.1.0), [Independent EPYC Benchmark](https://dev.to/frankchu/772ms-roc-010-runs-as-fast-as-rust-on-my-loop-47jf)): Eight years after Richard Feldman started designing Roc in 2018, the first official numbered release (`0.1.0`) landed — validating its _"fast, friendly, functional"_ claim on independent AMD EPYC benchmarks (running in the same performance class as Rust and Go `1.27` on tight compute loops) while pre-release ecosystem testing (`roc-signals`) crystallized crucial PIE/PIC host and version-pinning lessons.
2. **`LLVM 23.1` (`lld 23`) & `rustc` PGO/BOLT + Polonius Alpha (Aug–Nov 2026)** ([MaskRay lld 23](https://maskray.me/blog/tags/llvm/), [Nicholas Nethercote Sept 2026](https://nnethercote.github.io/2026/09/30/how-to-speed-up-the-rust-compiler-in-september-2026.html), [Rust Release Notes](https://doc.rust-lang.org/beta/releases.html)): `lld 23` doubled ELF commit activity (`141` commits vs. `72` in LLVM 22) to ship parallelized link phases; Rust's upgrade to **LLVM 23** (`#158734`) yielded a **1.2% mean wall-time speedup** across all rustc benchmarks, **PGO for Clippy** (`#159642`) hit up to **18% faster**, `rustc` ported its **PGO/LTO/BOLT** build pipeline to Rust, and **Polonius Alpha** + the new trait solver enabled on Nightly.

## Architecture & Evolution

### Roc `0.1.0` & Real-World Ecosystem Lessons (Verified)

- **Why the Zig Rewrite Paid Off**: Moving Roc's compiler from Rust (300k LOC, 20+ s rebuilds with pervasive `Bumpalo` `'a` lifetimes) to Zig (per-file compilation, ~1.3 s rebuilds on 100k LOC, arena allocators matching compiler lifetimes, built-in musl/static-linking tooling) enabled the rapid stabilization culminating in **`Roc 0.1.0` (Nov 30, 2026)** ([Rust-to-Zig Rewrite Summary](https://www.reddit.com/r/rust/comments/1ow5580/moving_from_rust_to_zig_richard_feldman_on/)).
- **Performance Validation (Third-Party, Dec 1, 2026)**: On an AMD EPYC 9D64 VM (4 vCPUs), Frank Chu benchmarked `Roc 0.1.0` against Rust and Go `1.27` (`772 ms` compute loop) and concluded Roc sits genuinely in the same runtime performance tier as Rust and Go ([dev.to Benchmark](https://dev.to/frankchu/772ms-roc-010-runs-as-fast-as-rust-on-my-loop-47jf)).
- **Operational & Host-ABI Gotchas from `roc-signals` (Nov 2026, Verified)**:
  - _PIE/PIC & ASLR Host Requirement (`roc-lang/roc#12949`)_: Hosts must be PIE/PIC-compatible to enable native executable ASLR; non-PIC Linux libc builds fail link/fuzz steps ([roc-signals#222](https://github.com/lukewilliamboswell/roc-signals/issues/222)).
  - _Optimizer Edge Cases & Strict Pinning_: `roc-lang/roc#12976` fixed a `spec_constr` segfault under `--opt size/speed` when a function returned a parameter captured by a returned closure. Because mismatched `roc:` headers only warn (`exit 2` from `roc check`) and `roc fmt` rewrites them, real-world suites (`roc-signals`) learned to **pin one exact Roc compiler version** in CI and run a non-gating candidate job for upgrades.

### LLVM 23 / `lld 23` / `rustc` Performance Engineering (Verified)

- **`lld 23.1` Parallel Linking**: Landed 141 ELF commits between Jan and July 2026 (vs. 72 in LLVM 22), parallelizing additional link phases and cutting task-runtime overhead to narrow the gap with `mold` and `wild` ([MaskRay](https://maskray.me/blog/tags/llvm/)).
- **`rustc` + LLVM 23 + PGO/BOLT**:
  - Upgrading `rustc` to **LLVM 23** (`#158734`) reduced mean wall-time by **1.2%** across the full compiler benchmark suite.
  - Enabling **PGO for Clippy** (`#159642`) delivered up to **18%** wall-time reduction.
  - Porting `rustc`'s **PGO/LTO/BOLT** optimized build pipeline into Rust simplifies reproducible post-link optimization.
  - CFG traversal improvements in dataflow analysis (`#160193`) cut `cranelift-codegen` borrow-checker fixpoint iterations from 1.5M to 90k (**~30% faster check build**), and raising the default compiler stack size (`#160535`) removed `ensure_sufficient_stack` overhead (up to ~3% fewer instructions).

## Design Trade-Offs & Failure Modes

- **Failure Modes to Watch**:
  1. _Floating Roc Nightlies Break Host/Fuzz ABIs_: Floating `releases/latest` in CI breaks `Encoding`/host arities silently or mid-week; with **`Roc 0.1.0`** shipped, pin `0.1.0` (and future tagged point releases) in Nix flakes rather than floating nightlies.
  2. _Polonius Alpha Compile-Time Tax_: While Polonius Alpha accepts more valid Rust borrow patterns on Nightly, it measurably increases compile time on macro-heavy crates like `serde` — keep it opt-in until optimizations land.
  3. _BOLT Relocations & Nix Determinism_: Applying LLVM BOLT post-link requires `--emit-relocs` during linking and representative training workloads; keep BOLT restricted to release binaries (like `rustc`, Clippy, or high-QPS Fleet daemons), not dev builds.

## Relevance to `developing-today/code` (Roc, ROC Arcade, Nix, Rust)

- **Pinning `Roc 0.1.0` in Nix**: Immediately evaluate upgrading `developing-today/code`'s Roc toolchain and **ROC Arcade** platform hosts to **`Roc 0.1.0`** (with PIE/PIC host verification per `#12949`), eliminating nightly drift.
- **Rust + LLVM 23 / `lld 23` + PGO Clippy**: As Nixpkgs rolls forward to Rust `1.99`–`1.100+` (LLVM 23) and `lld 23`, our Rust workspaces automatically inherit faster linking, 1.2%+ faster codegen, and up to 18% faster PGO-built Clippy in CI.

## Primary Citations

1. [GitHub — roc-lang/roc Release `0.1.0` (Nov 30, 2026)](https://github.com/roc-lang/roc/releases/tag/0.1.0) — First official numbered Roc release.
2. [772ms: Roc 0.1.0 Runs as Fast as Rust on My Loop (Frank Chu, Dec 1, 2026)](https://dev.to/frankchu/772ms-roc-010-runs-as-fast-as-rust-on-my-loop-47jf) — Independent AMD EPYC 9D64 benchmark comparing Roc `0.1.0`, Rust, and Go `1.27`.
3. [roc-signals#222 (Nov 13, 2026)](https://github.com/lukewilliamboswell/roc-signals/issues/222) — PIE/PIC host requirement (`roc#12949`), `spec_constr` fix (`roc#12976`), and compiler pinning lessons.
4. [How to Speed Up the Rust Compiler in September 2026 (Nicholas Nethercote, Sept 30, 2026)](https://nnethercote.github.io/2026/09/30/how-to-speed-up-the-rust-compiler-in-september-2026.html) — LLVM 23 (`-1.2%` wall time), PGO Clippy (`-18%`), Polonius Alpha, CFG dataflow (`-30%` on `cranelift-codegen`).
5. [Rust Release Notes](https://doc.rust-lang.org/beta/releases.html) — LLVM 23 update and PGO/LTO/BOLT Rust build pipeline port.
6. [MaskRay — `lld 23` ELF Changes (Aug 2026)](https://maskray.me/blog/tags/llvm/) — 141 ELF commits and parallelized link phases vs. `mold`/`wild`.
