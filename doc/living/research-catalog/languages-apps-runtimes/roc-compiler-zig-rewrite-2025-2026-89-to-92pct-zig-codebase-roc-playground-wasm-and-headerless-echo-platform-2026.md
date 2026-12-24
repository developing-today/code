---
slug: roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026
title: "Roc Compiler Zig Rewrite (2025–2026): 88.8%–91.7% Zig Codebase on roc-lang/roc, roc-playground ReleaseSmall Wasm (Zig 0.17.1) & Headerless echo Platform Status"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - roc-zig-compiler-wasm-playground-tracking-for-roc-arcade.md
  - zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md
---

# `Roc` Compiler Zig Rewrite (2025–2026): `88.8%`–`91.7%` Zig Codebase on `roc-lang/roc`, `roc-playground` `ReleaseSmall` Wasm (`Zig 0.17.1`) & Headerless `echo` Platform Status

## Summary

The **`Roc`** programming language (`roc-lang/roc`) has completed the bulk of its **compiler rewrite from Rust to Zig**: the main repository now reads **`88.8%`–`91.7%` Zig** (`7.3%`–`10.2%` Roc, `0.2%` Rust, `0.2%` C), while **`roc-lang/roc-playground`** compiles the new Zig-based compiler to **`ReleaseSmall` WebAssembly** (requiring **Node.js 24 LTS + Zig `0.17.1`**) and runs headerless `main!` programs via Roc's `echo` platform—though upstream explicitly notes the rewritten compiler is **still Work in Progress and not yet ready for general production use**.

## Architecture & Evolution

- **Why Zig for `Roc`**:
  - Replaces the legacy Rust+LLVM compiler architecture with a data-oriented Zig implementation designed for faster compiler builds, direct control over memory arenas/ABI layouts, and compact WebAssembly distribution (`ReleaseSmall`).
- **Browser Playground & Wasm Workflow (`roc-playground`)**:
  - Tracks upstream `roc-lang/roc` by pinning a full Git SHA in `roc-revision` and rebuilding Wasm artifacts via `npm run fetch-wasm`.
  - Executes headerless `main!` programs through Roc's `echo` platform, returning both `echo!` output and compiler diagnostics in the browser.

## Design Trade-Offs & Failure Modes

- **Pre-Production Stability Warning**: `roc-playground` explicitly states _"the Roc compiler is not yet ready for general use... There are many known bugs and issues with the Roc compiler."_ Production `ROC Arcade` builds must pin tested upstream SHAs and keep host ABI boundaries thin and versioned.
- **Fast-Moving Zig Toolchain Coupling**: Tracking `roc-lang/roc` requires keeping Nix dev-shells aligned with recent Zig point releases (e.g., `Zig 0.17.1` in `roc-playground`).

## Cross-Platform, Wasm & Android Implications

- Compiling the Roc compiler itself to `ReleaseSmall` Wasm unlocks **in-browser cartridge compilation and instant live-coding** for **`ROC Arcade`**—a huge leap over native-only toolchains!

## Concrete Relevance to `developing-today/code`

- **`ROC Arcade` Live-Coding & Nix Pins**: Track **[upstream `roc-revision` SHAs, `Zig 0.17.1` Nix overlays, and `ReleaseSmall` Wasm compiler embedding for `ROC Arcade`](roc-zig-compiler-wasm-playground-tracking-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `roc-lang/roc` language composition (`88.8%`–`91.7%` Zig, `7.3%`–`10.2%` Roc, `0.2%` Rust, `0.2%` C), `roc-playground` `ReleaseSmall` Wasm build, Node.js 24 LTS + Zig `0.17.1` toolchain requirement, `roc-revision` SHA workflow, headerless `main!` / `echo` platform execution, and explicit WIP / not-ready-for-general-use notice are verified directly from `github.com/roc-lang/roc` and `github.com/roc-lang/roc-playground`.

## Primary Citations

- [GitHub — `roc-lang/roc` (Primary Repository, `88.8%`–`91.7%` Zig)](https://github.com/roc-lang/roc)
- [GitHub — `roc-lang/roc-playground` (`ReleaseSmall` Wasm, Zig `0.17.1`, `echo` Platform & WIP Notice)](https://github.com/roc-lang/roc-playground)
