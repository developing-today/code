---
slug: rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026
title: "Rust 1.90–1.92 (Sep–Dec 2025): Default rust-lld Linker on x86_64-unknown-linux-gnu, Native cargo publish --workspace & x86_64-apple-darwin Tier 2 Demotion"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - rust-190-rust-lld-and-workspace-publish-audit-for-developing-today-code.md
  - zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md
---

# `Rust 1.90`–`1.92` (Sep–Dec 2025): Default `rust-lld` Linker on `x86_64-unknown-linux-gnu`, Native `cargo publish --workspace` & `x86_64-apple-darwin` Tier 2 Demotion

## Summary

Starting with **`Rust 1.90.0`** (September 18, 2025, followed by `1.92.0` on December 11, 2025), `rustc` switched the default linker on **`x86_64-unknown-linux-gnu`** to bundled **`rust-lld`**—significantly cutting incremental and release link times on Linux without requiring custom `.cargo/config.toml` `mold`/`lld` overrides—while adding native **`cargo publish --workspace`** multi-crate verification and demoting **`x86_64-apple-darwin`** to Tier 2 with host tools.

## Architecture & Evolution

- **Default `rust-lld` on Linux (`x86_64-unknown-linux-gnu`)**:
  - Replaces GNU `ld` as the out-of-the-box Linux x86_64 linker after extensive CI, Crater, and nightly benchmarking.
  - Clean opt-out escape hatch if any C/Nix/linker-script edge case regresses: `rustflags = ["-Clinker-features=-lld"]` under `[target.x86_64-unknown-linux-gnu]` in `.cargo/config.toml` (or `RUSTFLAGS`).
- **Native Workspace Publishing (`cargo publish --workspace`)**:
  - Verifies the full workspace build graph as if all crates were already published (including `--dry-run`), eliminating fragile third-party publish-ordering scripts.
- **Platform Tier Shift**:
  - `x86_64-apple-darwin` was demoted to **Tier 2 with host tools** (Aug 19, 2025), making `aarch64-apple-darwin` the primary Tier 1 macOS target.

## Design Trade-Offs & Failure Modes

- **Non-Atomic Workspace Publishes**: `cargo publish --workspace` is explicitly **not atomic**—a mid-run network or registry error can leave a partially published workspace requiring manual resume.
- **Custom Linker Scripts & Nix Wrappers**: Projects invoking custom GNU `ld`-specific flags or Nix `stdenv` linker wrappers should verify `rust-lld` compatibility before deleting legacy `.cargo/config.toml` overrides.

## Cross-Platform, Wasm & Android Implications

- Directly accelerates Linux x86_64 CI, Nix dev-shells, and cross-build host proc-macro linking while leaving Android NDK (`aarch64-linux-android`) and `wasm32` targets unaffected.

## Concrete Relevance to `developing-today/code`

- **Workspace Linker & Release Audit**: Audit **[`.cargo/config.toml` linker flags & Nix `rust-lld` compatibility across `developing-today/code`](rust-190-rust-lld-and-workspace-publish-audit-for-developing-today-code.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Rust 1.90.0` (Sep 18, 2025) making `rust-lld` default on `x86_64-unknown-linux-gnu` with `-Clinker-features=-lld` opt-out, native `cargo publish --workspace` (including non-atomic caveat), `x86_64-apple-darwin` Tier 2 demotion (Aug 19, 2025), and `Rust 1.92.0` (Dec 11, 2025) are verified directly from `blog.rust-lang.org`.

## Primary Citations

- [Rust Blog — Announcing `Rust 1.90.0` (Sep 18, 2025: `rust-lld`, `cargo publish --workspace`)](https://blog.rust-lang.org/2025/09/18/Rust-1.90.0/)
- [Rust Blog — Faster Linking Times with `1.90.0` Stable on Linux Using `LLD` (Sep 1, 2025)](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/)
- [Rust Blog Index — `Rust 1.92.0` (Dec 11, 2025) & `x86_64-apple-darwin` Tier 2 Demotion (Aug 19, 2025)](https://blog.rust-lang.org/)
