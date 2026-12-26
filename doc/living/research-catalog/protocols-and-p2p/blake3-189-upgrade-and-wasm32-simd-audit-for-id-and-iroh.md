---
slug: blake3-189-upgrade-and-wasm32-simd-audit-for-id-and-iroh
title: "Upgrading to blake3 >= 1.8.9 & Auditing wasm32_simd / zeroize Flags Across id, iroh-blobs & ROC Arcade"
category: protocols-and-p2p
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-06-25"
related_items:
  - blake3-180-to-189-2025-2026-hazmat-chaining-values-for-bao-iroh-wasm32-simd-20pct-speedup-no-std-x86-detect-and-avx-overread-fix-2026.md
  - iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md
---

# Upgrading to `blake3 >= 1.8.9` & Auditing `wasm32_simd` / `zeroize` Flags Across `id`, `iroh-blobs` & `ROC Arcade`

- **Revision**: `r2` (deep dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Pinning the Rust workspace to **`blake3 >= 1.8.9`** is a low-risk, high-value security and performance upgrade across `id`, `iroh-blobs`, `Fleet`, and `ROC Arcade`. Across `1.8.0`–`1.8.9` (Apr 2025 – 2026), upstream `BLAKE3-team/BLAKE3` stabilized **`blake3::hazmat`** for `Bao`/`Iroh` verified-streaming subtree chaining values, accelerated **`wasm32_simd` by `~20%`**, added **`no_std` x86/x86_64 runtime CPU detection**, hardened `Hash::to_hex`/`from_hex` toward constant-time execution, fixed **`blake3_xof_many_avx512` soundness (`1.8.8`)**, and patched **AVX2/AVX-512 assembly out-of-bounds page-boundary overreads (`1.8.9`)** that could segfault when an input buffer ended directly against an unreadable guard page ([GitHub — `BLAKE3-team/BLAKE3` Releases](https://github.com/BLAKE3-team/BLAKE3/releases/)).

Executing this upgrade cleanly requires auditing four workspace Cargo feature flags—`wasm32_simd`, `zeroize`, `rayon`, and `traits-preview`—so we capture the browser SIMD speedup and guard-page safety without triggering `digest v0.10`/`v0.11` semver splits or breaking non-SIMD Wasm targets.

## 2. Release Delta & Feature Audit Matrix (`1.8.0` → `1.8.9`)

| Version / Feature          | Verified Change                                                                                                                                                                                                                                        | Impact on `developing-today/code`                                                                                           |
| :------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------- |
| **`1.8.0`** (Apr 2025)     | Stabilized `blake3::hazmat` (replacing undocumented `blake3::guts`)                                                                                                                                                                                    | Clean public API for `Bao` / `iroh-blobs` 16 KiB chunk-group subtree verification                                           |
| **`1.8.3`** (Jan 2026)     | Rust 2024 Edition (MSRV `1.85`); `Hash::as_slice`; Miri intrinsics fix (`#507`); `no_std` x86/x86_64 CPU detection                                                                                                                                     | Verify workspace MSRV `>= 1.85`; unlocks `no_std` SIMD dispatch in embedded/minimal crates                                  |
| **`1.8.4`–`1.8.8`** (2026) | **`~20%` faster `wasm32_simd`**; disabled LTO on C intrinsics fixing Arch ARM builds (`#550`); short-input alignment (`#582`); constant-time hex; `blake3_xof_many_avx512` soundness fix (`1.8.8`); `traits-preview` bumped `digest` `v0.10` → `v0.11` | Directly accelerates `id-web` and ROC Arcade Wasm blob verification; watch `traits-preview` feature unification             |
| **`1.8.9`** (2026)         | Fixed **AVX2 and AVX-512 assembly out-of-bounds reads** at buffer ends (extra bytes were discarded, but overreads risked guard-page segfaults)                                                                                                         | **Mandatory workspace floor (`>= 1.8.9`)** for Linux/x86_64 `Fleet` & `id` servers handling `mmap`ed or guard-paged buffers |

## 3. Cargo Feature Flag Audit Plan (`id`, `iroh-blobs`, `ROC Arcade`)

### 3.1 `wasm32_simd` Target Gating

- **Enabling**: Enable `wasm32_simd` strictly on `wasm32` targets built with `-C target-feature=+simd128` (`[target.'cfg(all(target_arch = "wasm32", target_feature = "simd128"))'.dependencies]`), capturing the `~20%` `1.8.4+` browser hashing speedup for `id-web` Bao verification and ROC Arcade asset integrity checks.
- **Compatibility Guard**: Never enable `wasm32_simd` unconditionally for generic `wasm32-unknown-unknown` builds unless your browser floor guarantees WebAssembly SIMD128 (standard across modern Chrome/Firefox/Safari, but double-check embedded WebViews on older Android devices).

### 3.2 `zeroize` Feature for Keyed / KDF Contexts

- `blake3`'s `zeroize` feature clears internal `Hasher` and `OutputReader` key/chaining-value buffers on drop—and since `1.7.0`/`1.8.x`, `zeroize` avoids pulling `syn` proc-macro bloat ([RPMFind `b3sum 1.8.3` Changelog](https://www.rpmfind.net/linux/RPM/opensuse/tumbleweed/x86_64/b3sum-1.8.3-1.7.x86_64.html)).
- Enable `zeroize` in any `id` or `Fleet` crate that uses `blake3::keyed_hash` or `blake3::derive_key` on session secrets, while keeping plain content-addressing crates lightweight if desired.

### 3.3 `traits-preview` (`digest v0.11`) & `rayon` Isolation

- **Avoid Accidental `traits-preview` Leakage**: Because `1.8.4+` bumped `traits-preview` to `digest v0.11`, enabling it in one workspace crate can cause duplicate `digest` versions alongside crates pinned to `digest v0.10`. Audit `cargo tree -i blake3` and `cargo tree -i digest` before bumping.
- **Keep `rayon` Off Wasm / Mobile Single-Threaded Paths**: Enable `blake3/rayon` only on multi-core native desktop/server `Fleet` and `id` CLI/indexer crates (for multi-megabyte files/Nix store hashing), never in `wasm32` targets where OS threads are unavailable.

## 4. Failure Modes, Security Boundaries & Benchmarks

| Failure Mode                                  | Trigger                                                                                                                   | Detection & Mitigation                                                                                                                                        |
| :-------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Guard-Page Segfault on x86_64 (`< 1.8.9`)** | AVX2/AVX-512 assembly overreads past buffer tail into an unmapped guard page (e.g., `mmap`ed files or allocator redzones) | Pin `blake3 >= 1.8.9` in root `Cargo.toml` and verify via `cargo tree -i blake3`                                                                              |
| **Using BLAKE3 for Password Hashing**         | Misapplying BLAKE3 KDF to user passwords                                                                                  | **Prohibited**; BLAKE3 is intentionally fast—always use **Argon2id** for passwords ([Bazel BLAKE3 Module Docs](https://registry.bazel.build/modules/blake3/)) |
| **MSRV Regression (`< Rust 1.85`)**           | Older Nix/CI Rust toolchain fails to compile Rust 2024 Edition `blake3 1.8.3+`                                            | Verify `flake.nix` / CI Rust toolchain is `>= 1.85` before merging                                                                                            |
| **ARM64 LTO Miscompilation (`< 1.8.4`)**      | Enabling cross-language/thin LTO on C intrinsics on ARM64 Linux/Android                                                   | Fixed upstream in `1.8.4+` (`#550`); pinning `>= 1.8.9` clears it                                                                                             |

## 5. Cross-Platform, Wasm & Android Implications

- **Linux x86_64 (`Fleet` / `id` servers)**: Directly protected by `1.8.9`'s AVX2/AVX-512 overread fix and `1.8.8`'s `blake3_xof_many_avx512` soundness fix when hashing `mmap`ed blobs or Nix store archives.
- **Android ARM64 (`id-android` / Launchpad)**: Benefits from `NEON` acceleration and `#550`'s C-intrinsics LTO fix without risking ARM64 build breaks under release LTO.
- **WebAssembly (`id-web` / ROC Arcade)**: `+20%` `wasm32_simd` speedup accelerates client-side `iroh-blobs` 16 KiB Bao chunk-group verification and cartridge checksums.

## 6. Evidence Classification

### Verified Facts

- `blake3 1.8.9` fixed out-of-bounds reads in the AVX2 and AVX-512 assembly implementations (extra bytes were discarded, but overreads risked guard-page faults) ([GitHub — `BLAKE3-team/BLAKE3` Releases](https://github.com/BLAKE3-team/BLAKE3/releases/)).
- `1.8.0`–`1.8.8` introduced `blake3::hazmat`, Rust 2024 Edition (MSRV `1.85`), `no_std` x86/x86_64 CPU detection, `~20%` faster `wasm32_simd`, `digest v0.11` under `traits-preview`, disabled LTO on C intrinsics (`#550`), constant-time hex conversions, and `blake3_xof_many_avx512` soundness fix (`1.8.8`) ([GitHub — `BLAKE3-team/BLAKE3` Releases](https://github.com/BLAKE3-team/BLAKE3/releases/)).
- BLAKE3 is explicitly unsuitable for password hashing (use Argon2id) ([Bazel BLAKE3 Module Docs](https://registry.bazel.build/modules/blake3/)).

### Vendor / Community Claims

- Upstream release notes report `~20%` speedup for `wasm32_simd` in `1.8.4+`.

### Speculation & Open Prototype Questions

- Exact MB/s throughput delta of `blake3 1.8.9` with `wasm32_simd` on real `id-web` 16 KiB Bao verified-streaming payloads across Chrome, Firefox, and Safari has not yet been benchmarked in our repo.

## 7. Relevance to `developing-today/code`

- **`id` & `iroh-blobs`**: Pin `blake3 = ">=1.8.9"` across the workspace to eliminate AVX2/AVX-512 guard-page overreads on `mmap`ed blob stores and enable `zeroize` on keyed-hash/KDF paths.
- **Fleet**: Safe high-throughput `rayon` + AVX2/AVX-512 hashing for Nix binary-cache indexing and DRBD/backup verification on Threadripper/EPYC nodes.
- **Roc & ROC Arcade (`#28437`)**: Enable target-gated `wasm32_simd` for fast browser cartridge and asset hash verification.
- **Launchpad & Super**: Android ARM64 builds inherit `#550`'s C-intrinsics LTO fix; Super CI checks should enforce `cargo tree -i blake3` showing zero `< 1.8.9` transitive duplicates.

## 8. Primary Citations & Related Research

- [GitHub — `BLAKE3-team/BLAKE3` Releases (`1.8.0`–`1.8.9`)](https://github.com/BLAKE3-team/BLAKE3/releases/)
- [Bazel Central Registry — `BLAKE3` Specification & Argon2 Warning](https://registry.bazel.build/modules/blake3/)
- [RPMFind — `b3sum 1.8.3` Changelog (`zeroize` without `syn`, `oneTBB`, Rust 2024)](https://www.rpmfind.net/linux/RPM/opensuse/tumbleweed/x86_64/b3sum-1.8.3-1.7.x86_64.html)
- Parent deep dive: [BLAKE3 `1.8.0`–`1.8.9` Deep Dive](./blake3-180-to-189-2025-2026-hazmat-chaining-values-for-bao-iroh-wasm32-simd-20pct-speedup-no-std-x86-detect-and-avx-overread-fix-2026.md)
