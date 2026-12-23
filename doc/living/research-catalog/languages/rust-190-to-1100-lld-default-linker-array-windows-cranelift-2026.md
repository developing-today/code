---
slug: rust-190-to-1100-lld-default-linker-array-windows-cranelift-2026
title: "Rust 1.90–1.100 (Sep 2025–Nov 2026): rust-lld Default Linker, array_windows, Workspace Publish & Cranelift Status"
category: languages
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - rust-lld-and-workspace-ci-tuning-for-developing-today.md
  - roc-rust-to-zig-compiler-rewrite-487-days-2026.md
---

# `Rust 1.90`–`1.100` (Sep 2025–Nov 2026): `rust-lld` Default Linker, `array_windows`, Workspace Publish & `Cranelift` Status

## Summary

From **`Rust 1.90.0`** (Sep 18, 2025) through **`Rust 1.100.1`** (Nov 27, 2026), the Rust toolchain focused heavily on **developer iteration speed and build ergonomics**: enabling **`rust-lld` by default** on `x86_64-unknown-linux-gnu`, adding native **workspace publishing** in Cargo, stabilizing **`slice::array_windows` (`&[T; N]`)** in `1.94.0`, and pushing flagship compilation goals—while the **production-ready `Cranelift` codegen backend** stalled in 2025H2 due to lack of funding.

## Architecture & Evolution

- **`Rust 1.90.0` (Sep 18, 2025)**:
  - **`rust-lld` Default on `x86_64-unknown-linux-gnu`**: Significantly cuts link times for large binaries, debuginfo-heavy builds, and incremental rebuilds. Opt-out via `-C linker-features=-lld` in `RUSTFLAGS` or `.cargo/config.toml` when parallel linker RAM/CPU spikes hurt constrained machines.
  - **Cargo Workspace Publishing**: Runs full-workspace build verification (including dry-runs) as if crates were already published, though publishes remain **non-atomic** on network or registry failures.
- **`Rust 1.94.0` (Mar 5, 2026)**:
  - Stabilized **`array_windows`** on slices (yielding fixed-size `&[T; N]` with inferred `N`, eliminating bounds checks on fixed-stride parsing/codec loops) and updated TOML support (`\xHH`/`\e`, multiline inline tables with trailing commas).
- **2025H2 Project Goals Update (May 18, 2026) & `1.100.1` (Nov 27, 2026)**:
  - Pursued 41 goals (13 Flagship), including "Flexible, fast(er) compilation" (`build-std`, Parallel Front End, "Relink don't Rebuild"), Ferrocene Language Specification (`FLS`) cadence alignment (`1.93.1`–`1.95.0`), and `a-mir-formality` borrow-checker modeling.
  - **`Production-ready cranelift backend`** (`bjorn3`, Trifecta Tech Foundation) was explicitly marked **Not completed (lack of funding)**.

## Design Trade-Offs & Failure Modes

- **Parallel Linker Memory Spikes**: `rust-lld`'s parallelism speeds up beefy workstations/CI runners but can trigger OOM pressure on small VMs unless capped or disabled (`-C linker-features=-lld`).
- **Non-Atomic Workspace Publish**: Partial workspace publishes can still occur on transient crates.io errors.

## Cross-Platform, Wasm & Android Implications

- `rust-lld` default applies to `x86_64-unknown-linux-gnu` (matching Linux CI and Nix builders); `array_windows` directly benefits portable Rust/Wasm/Android codecs (`id-codec`).

## Concrete Relevance to `developing-today/code`

- **CI & Codec Optimization**: Audit **[`rust-lld` parallelism & `array_windows` adoption in `developing-today/code`](rust-lld-and-workspace-ci-tuning-for-developing-today.md)** for faster incremental builds and bounds-check-free window loops.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Rust 1.90.0` (Sep 18, 2025) `rust-lld` default + `-C linker-features=-lld` + non-atomic workspace publish, `Rust 1.94.0` (Mar 5, 2026) `array_windows`, `Rust 1.100.1` (Nov 27, 2026), and May 18, 2026 Project Goals update (41 goals, 13 Flagship, `Cranelift` not completed due to lack of funding, `FLS` cadence) are verified from `blog.rust-lang.org`.

## Primary Citations

- [Rust Blog — Faster Linking Times with `1.90.0` Using `LLD` (Sep 1, 2025)](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/)
- [Rust Blog — Announcing `Rust 1.90.0` (Sep 18, 2025)](https://blog.rust-lang.org/2025/09/18/Rust-1.90.0/)
- [Rust Blog — Announcing `Rust 1.94.0` (`array_windows`, Mar 5, 2026)](https://blog.rust-lang.org/2026/03/05/Rust-1.94.0/)
- [Rust Blog — Project Goals Update (Apr 2026 / Published May 18, 2026)](https://blog.rust-lang.org/2026/05/18/project-goals-2026-04/)
- [Rust Blog — Release Announcements Index (`1.92.0`–`1.100.1`)](https://blog.rust-lang.org/releases/)
