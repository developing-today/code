---
slug: zig-015-016-std-io-incremental-compilation-2026
title: "Zig 0.15–0.16 (2025–2026): std.Io Fibers, Writergate, zig-pkg, and 50ms Incremental Compilation"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - rust-190-to-1100-fast-builds-wild-linker-2026.md
  - ../crosscutting/latency-ladder.md
---

# Zig `0.15`–`0.16` (2025–2026): `std.Io` Fibers, `Writergate`, `zig-pkg`, and 50ms Incremental Compilation

## Summary

Across **Zig `0.15.1`/`0.15.2`** (late 2025) and **Zig `0.16.0`** (2026), Zig completed three major architectural shifts: **removing legacy `usingnamespace`/`async`/`await`** while introducing **`std.Io` swappable fiber-based I/O** (`io_uring` on Linux, Grand Central Dispatch on macOS) passed explicitly like `Allocator`; replacing hidden `.zig-cache` dependencies with a visible project-local **`zig-pkg`** directory + `--fork` overrides; and advancing **`zig build --watch -fincremental`** to **50–70ms incremental rebuilds** on real applications.

## Architecture & Evolution

- **Zig `0.15` Cleanup & `Writergate` (Late 2025)**:
  - Removed `usingnamespace` and old stackless `async`/`await` keywords, tightened `undefined` arithmetic and lossy int-to-float coercions, upgraded to **LLVM 20** and **glibc 2.42** (with static native glibc linking), and added threaded codegen plus non-LLVM Tier-1 target standards.
  - Overhauled streaming I/O into `std.Io.Writer` and `std.Io.Reader` (deleting `CountingWriter` and `BufferedWriter`, reworking `std.compress.flate`).
- **Zig `0.16` Runtime I/O, Type Resolution & Packaging (2026)**:
  - **Swappable `std.Io.Evented`**: Passes an `Io` interface parameter (mirroring `std.mem.Allocator`) backed by fibers on `io_uring` (Linux) or Grand Central Dispatch (macOS)—eliminating function-coloring so the same function runs synchronously or asynchronously.
  - **Type Resolution Redesign (Mar 2026)**: Matthew Lugg's overhaul distinguishes pointer alignment types cleanly (`*u8` vs `*align(5) u8`, still coercible), treats `*comptime_int` as a runtime type, and emits precise field/alignment dependency-loop diagnostics.
  - **Project-Local `zig-pkg` + `--fork`**: Moves dependency source trees out of hidden caches into a visible `zig-pkg/` folder next to `build.zig` (add to `.gitignore`) and adds `zig build --fork=/path/to/local/package` for instant local overrides.
- **50ms Incremental Compilation (`-fincremental`)**:
  - Pipeline splits AST -> ZIR -> incremental semantic analysis -> custom in-place ELF linker. On the Fizzy pixel editor, 5-second cold builds drop to **50–70ms incremental rebuilds** (`zig build --watch -fincremental`).

## Design Trade-Offs & Failure Modes

- **Incremental Compilation Maturity Gaps**: Core team Tracy profiles (July 2026) show `resolveReferencesInner` consuming ~30ms of a 37ms update, the custom incremental ELF linker is mature primarily on **`x86_64-linux`**, and persistent on-disk incremental caches across compiler restarts have not yet shipped.
- **Pre-1.0 Breaking Churn**: `0.15` (`Writergate`, `usingnamespace` removal) and `0.16` (type resolution, `zig-pkg`, `std.Io`) require non-trivial migration work; every downstream project (including Roc's Zig compiler rewrite) must pin exact Zig toolchains in Nix.

## Cross-Platform, Wasm & Android Implications

- Zig's cross-compilation toolchain (`zig cc`, bundled musl/glibc/MinGW, Wasm, Android NDK targets) remains unmatched for single-command hermetic cross-builds, while `std.Io.Evented` now targets native OS async primitives on Linux and macOS.

## Concrete Relevance to `developing-today/code`

- **Roc Compiler & Native Hosts**: Because Roc's 2026 compiler rewrite is written in Zig, Zig `0.16`'s 50ms incremental rebuilds and `zig-pkg` directly accelerate Roc compiler/host iteration inside our pinned Nix shells.
- **Uncolored Async Design Lesson**: Passing `Io` explicitly like `Allocator` is a clean reference pattern for deterministic simulation testing in `id` (`id-sim-sdk`) where virtual clocks/I/O can be swapped without `async fn` viral coloring.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Zig `0.15.1` release notes (`usingnamespace`/`async` removal, `std.Io.Writer`/`Reader`, LLVM 20, glibc 2.42), Zig `0.16` features (`std.Io.Evented` `io_uring`/GCD, type resolution redesign, `zig-pkg`, `--fork`), and July 2026 incremental compilation profiles (5s cold -> 50–70ms incremental, `resolveReferencesInner` 30ms/37ms, `x86_64-linux` ELF scope) are documented in official Zig release notes and core-team deep-dive analyses.

## Primary Citations

- [Zig 0.15.1 Official Release Notes](https://ziglang.org/download/0.15.1/release-notes.html)
- [Zig 0.16 New Features: std.Io, Type Resolution & zig-pkg (Apr 2026)](https://daily.dev/blog/zig-0-16-new-features-release-date-developers-need-to-know/)
- [Zig's Incremental Compilation: 50ms Rebuilds Core Team Analysis (Jul 29, 2026)](https://www.developersdigest.tech/blog/zig-incremental-compilation-internals-hn-analysis)
