# BLAKE3 (`1.8.0`–`1.8.9`, Dec 2026) & `bao-tree`: `blake3::hazmat`, WASM SIMD, Supply-Chain & AVX-512 Hardening

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b049`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Iroh 1.0 & `iroh-blobs` 0.90→1.0](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [Starter: BLAKE3 `1.8.9` `hazmat` & `bao-tree` Verified Streaming for `id` and Nix Cache](./starter-blake3-189-hazmat-and-bao-tree-verified-streaming-for-id-and-nix-cache-2026.md)

## 1. Executive Summary

Between March 2025 (`1.8.0`) and December 2026 (`1.8.9`), the official [BLAKE3](https://github.com/BLAKE3-team/BLAKE3/releases/) Rust crate and C library underwent a pivotal hardening and ecosystem-unification cycle. Most importantly for P2P and content-addressed infrastructure, `1.8.0` introduced the public `blake3::hazmat` API, allowing [`iroh-blobs`](https://www.iroh.computer/blog/blake3-hazmat-api) and [`bao-tree`](https://crates.xuanwu.openatom.cn/crate/bao-tree?version=0.15.0) to retire forked BLAKE3 crates and eliminate C/Rust symbol collisions across Rust dependency graphs. Subsequent point releases (`1.8.4`–`1.8.9`) delivered ~20% faster `wasm32_simd`, `no_std` x86 CPU feature detection, removal of a compromised transitive crate (`arrayref`), constant-time hex helpers, and an AVX2/AVX-512 assembly out-of-bounds overread fix.

## 2. Architecture: Merkle Tree Inside & `bao-tree` Verified Streaming

- **Single Algorithm, Four Primitives**: Specified in the BLAKE3 paper and [C2SP](https://registry.bazel.build/modules/blake3/), BLAKE3 uses a 1 KiB chunk Merkle tree with domain-separated flags (`is_root` only on the final root node), providing hashing, keyed MAC, KDF, and XOF without length-extension vulnerabilities.
- **Why `blake3::hazmat` Matters**: Verified streaming protocols (`bao`, `bao-tree`, `iroh-blobs`) require computing and combining intermediate subtree chaining values rather than just the final root hash. Previously, downstream crates had to fork `blake3` or rely on undocumented `blake3::guts`, causing link-time symbol collisions whenever an application depended on both upstream `blake3` and the fork ([Iroh `blake3::hazmat` blog](https://www.iroh.computer/blog/blake3-hazmat-api)). `blake3::hazmat` (`1.8.0+`) exposes `HasherExt`, `merge_subtrees_non_root`, and `merge_subtrees_root` with explicit type separation between chaining values and root hashes.
- **`bao-tree` Chunk Groups**: Unlike original Bao's fixed 1 KiB leaf granularity (which incurs ~6.25% outboard overhead for 64-byte parent hashes per 1 KiB chunk), [`bao-tree`](https://crates.xuanwu.openatom.cn/crate/bao-tree?version=0.15.0) (`0.15.0+`) supports configurable chunk groups (e.g., 16 KiB groups in `iroh-blobs`) and sparse range-set queries, slashing outboard metadata size while preserving streaming verification over untrusted peers and HTTP/3 or QUIC transports.

## 3. Release Timeline & Security Hardening (`1.8.0` → `1.8.9`)

| Version             | Date         | Key Changes (Verified from [GitHub Releases](https://github.com/BLAKE3-team/BLAKE3/releases/))                                                                                                                                      |
| :------------------ | :----------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`1.8.0`**         | Mar 30, 2025 | Added `blake3::hazmat` (replacing deprecated `blake3::guts`) for Bao/Iroh subtree chaining values.                                                                                                                                  |
| **`1.8.1`–`1.8.2`** | Apr 2025     | CMake `BLAKE3_USE_TBB=1` transitive dependency fixes (`#460`, `#461`).                                                                                                                                                              |
| **`1.8.3`**         | Apr 20, 2025 | Added `serde` Cargo feature for `Hash`; disabled NEON by default on big-endian AArch64.                                                                                                                                             |
| **`1.8.4`**         | Jan 8, 2026  | Rust 2024 Edition & MSRV `1.85`; ~20% faster `wasm32_simd` (`@lamb356`); `no_std` x86/x86-64 runtime CPU feature detection; Miri `wrapping_add` UB fixes (`#507`); `digest` `0.10`→`0.11` under `traits-preview`; `Hash::as_slice`. |
| **`1.8.5`**         | 2026         | Forcibly disabled LTO when compiling C intrinsics from Rust build (`#550`, fixing Arch Linux ARM builds).                                                                                                                           |
| **`1.8.6`**         | Apr 24, 2026 | `update_mmap` / `update_mmap_rayon` / `b3sum` use `seek` instead of metadata length and tolerate mmap failure (enables hashing Linux block devices and Windows `NUL`).                                                              |
| **`1.8.7`**         | 2026         | **Supply-chain fix**: Removed the `arrayref` dependency after its crates.io owner account was compromised.                                                                                                                          |
| **`1.8.8`**         | Aug 20, 2026 | Short-input alignment optimizations (`#582`), soundness fix in hidden `blake3_xof_many_avx512`, more likely constant-time `Hash::to_hex` / `Hash::from_hex`.                                                                        |
| **`1.8.9`**         | Dec 2026     | **Memory-safety fix**: Fixed out-of-bounds overreads in AVX2 and AVX-512 assembly implementations (discarded bytes could crash if the adjacent memory page was unreadable).                                                         |

## 4. Failure Modes & Design Trade-Offs

- **Not a Password Hash**: BLAKE3 is explicitly designed for maximum SIMD/multi-core throughput; never use it for password storage or low-entropy key derivation (use Argon2 instead, per [official docs](https://registry.bazel.build/modules/blake3/)).
- **`hazmat` Misuse Risk**: Confusing root vs. non-root chaining flags silently produces incompatible hashes; keep all `hazmat` calls encapsulated inside `bao-tree` or audited helpers.
- **Upgrade Urgency**: Any workspace pinned to `blake3 < 1.8.9` misses both the `arrayref` supply-chain removal (`1.8.7`) and the AVX2/AVX-512 page-boundary overread fix (`1.8.9`).

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm / Cloudflare Workers**: Enabling `wasm32_simd` on `1.8.4+` yields ~20% faster client-side chunk verification in browsers and Workers without native bindings.
- **Android / ARM64**: NEON acceleration works out-of-the-box on little-endian AArch64, and `1.8.5` resolves LTO miscompilations in C intrinsics on ARM toolchains.
- **`no_std` / Embedded**: `1.8.4+` enables x86/x86-64 runtime SIMD detection without `std`, useful for constrained runtimes or unikernels.

## 6. Concrete Relevance to `developing-today/code`

- **`id` & `iroh-blobs`**: Pin `blake3 >= 1.8.9` across Cargo workspaces to inherit the AVX2/AVX-512 overread fix, drop `arrayref`, and ensure zero duplicate BLAKE3 symbols alongside `iroh-blobs` / `bao-tree`.
- **Cloudflare / Nix Binary Cache & `launchpad`**: Pair `bao-tree` chunk-group outboard hashes with R2/Cloudflare range requests so `fleet` nodes and `launchpad` agents can stream-verify large Nix NARs or disk images incrementally and abort corrupted transfers on the first bad 16 KiB chunk group instead of after a full multi-GB download.

## 7. Verification & Epistemic Status

- **Verified facts**: All `1.8.0`–`1.8.9` release notes ([BLAKE3 GitHub Releases](https://github.com/BLAKE3-team/BLAKE3/releases/)), `blake3::hazmat` fork retirement rationale ([Iroh blog](https://www.iroh.computer/blog/blake3-hazmat-api)), `bao-tree 0.15.0` chunk-group verified streaming ([OpenAtom Crates mirror](https://crates.xuanwu.openatom.cn/crate/bao-tree?version=0.15.0)), and C2SP/Argon2 guidance ([Bazel Central Registry](https://registry.bazel.build/modules/blake3/)).
- **Vendor / Community Claims**: The ~20% `wasm32_simd` speedup is reported in upstream `1.8.4` release notes and should be benchmarked on target Cloudflare Workers / browser workloads.
