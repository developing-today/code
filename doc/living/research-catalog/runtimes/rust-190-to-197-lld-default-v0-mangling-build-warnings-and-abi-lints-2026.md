---
slug: rust-190-to-197-lld-default-v0-mangling-build-warnings-and-abi-lints-2026
title: "Rust 1.90–1.97 (Late 2025–2026): Default LLD on Linux, v0 Symbol Mangling Default, resolver.lockfile-path & FFI/ABI Safety Lints"
category: runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - rust-v0-mangling-and-lockfile-path-for-nix-builds.md
---

# `Rust 1.90`–`1.97` (Late 2025–2026): Default `LLD` on Linux, `v0` Symbol Mangling Default, `resolver.lockfile-path` & FFI/ABI Safety Lints

## Summary

From **`Rust 1.90`** through **`Rust 1.97`** (late 2025–2026), the Rust toolchain delivered major build-speed, Cargo, and FFI/ABI hardening wins: **`LLD`** became the default linker on `x86_64-unknown-linux-gnu` (`1.90`, cutting incremental link times up to `7x`), **`v0` symbol mangling** became the default, Cargo stabilized **`build.warnings`** and **`resolver.lockfile-path`** (unlocking clean read-only Nix/sandbox builds), and `rustc` added strict FFI/ABI lints (`invalid_runtime_symbol_definitions`, `c_void_returns`, hard-error `no_mangle_generic_items`).

## Architecture & Evolution

- **Linker & Build Speed (`1.90`–`1.97`)**:
  - `Rust 1.90` switched `x86_64-unknown-linux-gnu` to parallel **LLD** by default (`20–40%` faster builds, up to `7x` faster incremental linking) and added dependency-ordered `cargo publish --workspace`.
  - `Rust 1.91` promoted `aarch64-pc-windows-msvc` to Tier 1; ongoing compiler improvements cut large workspace incremental rebuilds dramatically (e.g., Roc's legacy Rust codebase dropped from `10 s` on `1.85` to `3.4 s` on `1.97.0`).
- **Cargo & Read-Only Build Ergonomics (`doc.rust-lang.org/releases.html`)**:
  - **`resolver.lockfile-path`**: Points Cargo at an external lockfile path when building from read-only source trees (ideal for Nix/CI sandboxes).
  - **`build.warnings`**: Declarative Cargo config controlling local-package warning enforcement in CI (cleanly replacing brittle `RUSTFLAGS=-Dwarnings`).
  - `cargo clean` now refuses to wipe `--target-dir` paths that do not look like Cargo target directories.
- **ABI, FFI & Symbol Mangling Hardening**:
  - **`v0` Symbol Mangling Default**: Cleaner, unambiguous generic/lifetime encoding, replacing legacy mangling.
  - **ABI Safety Lints**: Deny-by-default `invalid_runtime_symbol_definitions` (`memcmp`, `memset`, `strlen`), warn-by-default `c_void_returns`, `no_mangle_generic_items` upgraded to a **hard error**, empty `#[export_name = ""]` error, and `pin!` deref-coercion unsoundness fix (regressed since `1.88.0`).

## Design Trade-Offs & Failure Modes

- **Old Profiler/Debugger Breakage on `v0` Mangling**: Legacy `perf`, `gdb`, or crash-symbolication pipelines that lack `v0` demangling support will emit raw mangled names until upgraded.
- **6-Week Cadence / ~6-Month Support Window**: Rust issues zero post-EOL security backports (e.g., `1.91` EOL), making pinned-forever toolchains a security and compliance liability.
- **Memory Spikes with Parallel LLD**: On RAM-constrained CI runners, LLD's aggressive parallelism can increase peak RSS unless bounded.

## Cross-Platform, Wasm & Android Implications

- Unifies LLD behavior across native Linux, ARM, and Wasm targets; stricter `#[export_name]` / `#[link_name]` / `c_void` checks catch Android JNI and C-ABI bugs at compile time.

## Concrete Relevance to `developing-today/code`

- **Nix & Monorepo CI**: Adopt **[`resolver.lockfile-path`, `build.warnings`, and `v0` demangling checks in Nix/CI builds](rust-v0-mangling-and-lockfile-path-for-nix-builds.md)** across `id`, `Fleet`, `Super`, and `Launchpad`.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Rust 1.90` LLD default on `x86_64-unknown-linux-gnu` + `--workspace` publish, `Rust 1.91` Windows ARM64 Tier 1 + 6-week/6-month EOL cadence, `v0` mangling default, `resolver.lockfile-path`, `build.warnings`, `invalid_runtime_symbol_definitions`, `c_void_returns`, `no_mangle_generic_items` hard error, and `pin!` coercion fix are verified from `doc.rust-lang.org/releases.html`, `medium.com/rustaceans`, and `herodevs.com`.

## Primary Citations

- [Rust Official Release Notes (`v0` Mangling, `resolver.lockfile-path`, `build.warnings`, FFI Lints)](https://doc.rust-lang.org/releases.html)
- [Rustaceans — `Rust 1.90` Default `LLD` Linker & Workspace Publishing (Oct 19, 2025)](https://medium.com/rustaceans/rust-1-90-the-speed-update-lld-linker-makes-everything-7x-faster-30a79af465bf)
- [HeroDevs — `Rust 1.91` EOL & 6-Week Release Cadence Operational Impact](https://www.herodevs.com/blog-posts/when-rust-1-91-reaches-end-of-life-what-it-means-for-security-stability-and-long-term-maintenance)
