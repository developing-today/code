---
slug: blake3-180-to-189-2025-2026-hazmat-chaining-values-for-bao-iroh-wasm32-simd-20pct-speedup-no-std-x86-detect-and-avx-overread-fix-2026
title: "BLAKE3 1.8.0–1.8.9 (Apr 2025 – 2026): Official blake3::hazmat for Bao/Iroh, +20% wasm32_simd Speedup, no_std x86 CPU Detection, zeroize & AVX2/AVX-512 Overread Fix"
category: protocols-and-p2p
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - blake3-189-upgrade-and-wasm32-simd-audit-for-id-and-iroh.md
  - iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md
---

# `BLAKE3` `1.8.0`–`1.8.9` (Apr 2025 – 2026): Official `blake3::hazmat` for `Bao`/`Iroh`, `+20%` `wasm32_simd` Speedup, `no_std` x86 CPU Detection, `zeroize` & AVX2/AVX-512 Overread Fix

## Summary

Across **`BLAKE3 1.8.0` through `1.8.9`** (April 2025 – 2026, C2SP-specified), the official `blake3` Rust crate and C implementation delivered major upgrades directly benefiting **`Iroh`**, **`Bao`**, and **WebAssembly** builds: stabilizing **`blake3::hazmat`** (replacing undocumented `blake3::guts`) for verified-streaming subtree chaining values, accelerating **`wasm32_simd` by `~20%`**, enabling **`no_std` x86/x86_64 runtime CPU feature detection**, upgrading to **Rust 2024 Edition** (MSRV `1.85`), hardening `Hash::to_hex`/`from_hex` toward constant-time execution, and patching **AVX2/AVX-512 assembly out-of-bounds page-boundary overreads (`1.8.9`)** and `blake3_xof_many_avx512` soundness (`1.8.8`).

## Architecture & Evolution

- **Single-Algorithm Merkle-Tree Hash**: Combines PRF, MAC, KDF, XOF, and verified streaming (`Bao`) in one 256-bit default primitive—immune to SHA-2 length-extension attacks and parallelizable across SIMD (`SSE2`, `SSE4.1`, `AVX2`, `AVX-512`, `NEON`, `WASM128`) and threads (`rayon` in Rust, `oneTBB` in C since `1.7.0`).
- **Key `1.8.x` Milestones (`1.8.0` -> `1.8.9`)**:
  - **`1.8.0` (Apr 2025)**: Introduced documented **`blake3::hazmat`** for `Bao` and `Iroh` direct chunk/subtree chaining-value manipulation.
  - **`1.8.3` (Jan 2026)**: Rust 2024 Edition (MSRV `1.85`), `Hash::as_slice`, Miri intrinsics pointer-wrapping fixes (`#507`), and **`no_std` x86/x86_64 CPU feature detection**.
  - **`1.8.4`–`1.8.9` (2026)**: **`~20%` faster `wasm32_simd`**, `digest v0.11` (`traits-preview`), disabled LTO on C intrinsics fixing Arch ARM builds (`#550`), short-input alignment optimizations (`#582`), constant-time hex conversions, `blake3_xof_many_avx512` soundness fix (`1.8.8`), and **AVX2/AVX-512 out-of-bounds read fix (`1.8.9`)** preventing page-boundary segfaults on unreadable guard pages.

## Design Trade-Offs & Failure Modes

- **Not a Password Hash**: `BLAKE3` is intentionally fast—never use it for password storage or password-based key derivation (use **Argon2id**).
- **`traits-preview` Semver Break**: Upgrading across `1.8.4+` bumped `digest` from `v0.10` to `v0.11` behind the `traits-preview` feature; audit workspace `Cargo.lock` before enabling `traits-preview`.

## Cross-Platform, Wasm & Android Implications

- `1.8.9` improves both `wasm32_simd` browser hashing (`~20%`) and `no_std`/ARM64 Android builds (`NEON` + C-intrinsics LTO fix).

## Concrete Relevance to `developing-today/code`

- **Workspace Dependency Audit**: Pin **[`blake3 >= 1.8.9` and audit `wasm32_simd` / `zeroize` flags across `id`, `iroh-blobs`, and `ROC Arcade`](blake3-189-upgrade-and-wasm32-simd-audit-for-id-and-iroh.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `blake3 1.8.0` (`blake3::hazmat`), `1.8.3` (Rust 2024 Edition, MSRV `1.85`, `no_std` x86 CPU detect, Miri `#507`), `1.8.4+` (`~20%` `wasm32_simd` speedup, `digest v0.11` on `traits-preview`), `1.8.8` (short-input alignment, `blake3_xof_many_avx512` soundness, constant-time hex), `1.8.9` (AVX2/AVX-512 assembly out-of-bounds read fix), and C `oneTBB` (`1.7.0`) are verified directly from `github.com/BLAKE3-team/BLAKE3/releases/`.

## Primary Citations

- [GitHub — `BLAKE3-team/BLAKE3` Releases (`1.8.0`–`1.8.9`: `hazmat`, `wasm32_simd`, `no_std` Detect & AVX Overread Fix)](https://github.com/BLAKE3-team/BLAKE3/releases/)
- [Bazel Central Registry — `BLAKE3` Specification, `C2SP` Reference & Argon2 Password Warning](https://registry.bazel.build/modules/blake3/)
- [RPMFind — `b3sum 1.8.3` Changelog (`1.7.0` `oneTBB`, `mmap`, `zeroize` Without `syn`, `1.8.3` Rust 2024)](https://www.rpmfind.net/linux/RPM/opensuse/tumbleweed/x86_64/b3sum-1.8.3-1.7.x86_64.html)
