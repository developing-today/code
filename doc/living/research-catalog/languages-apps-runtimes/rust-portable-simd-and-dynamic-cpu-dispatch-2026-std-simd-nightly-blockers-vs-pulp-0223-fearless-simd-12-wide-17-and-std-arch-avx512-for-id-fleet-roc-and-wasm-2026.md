# Rust Portable SIMD & Dynamic CPU Dispatch in 2026 (`std::simd` Nightly Blockers vs. `pulp 0.22.3`, `fearless_simd 1.2`, `wide 1.7` & `std::arch` AVX-512) for `id`, `fleet`, `Roc`, and Wasm

- **Catalog lane**: Languages, Apps & Runtimes (Lane 3)
- **Batch**: `research-library-lane3-b200-v1`
- **Status**: `r2` deep-dive reference (verified against `rust-lang/portable-simd#364`, `Lib.rs pulp 0.22.3`, `Rust 1.89` AVX-512 stabilization, `Rust 1.100`/`1.101` Dec 2026 status, and `rustyjson 0.4.2` Dec 2026 as of December 2026)
- **Scope**: **Stable Rust SIMD & runtime dispatch landscape (2025–2026)** — why **`std::simd` (`portable-simd`) remains nightly-only** through late 2026 (`Rust 1.100`/`1.101`), how **`pulp 0.22.3`**, **`fearless_simd 1.2`**, and **`wide 1.7`** bridge stable `std::arch` (including AVX-512 stabilized in Rust `1.89`) across x86_64, AArch64 NEON, and `wasm32-simd128`, and why LLVM float auto-vectorization cannot be trusted for kernels — contrasted against [Google Highway `1.4.0` & Rust `pulp`](./google-highway-140-sve-i8mm-avx102-numa-topology-and-rust-pulp-2026.md) and [OxiBLAS, `faer` & `OpenBLAS` Dynamic Arch](./oxiblas-faer-and-openblas-dynamic-arch-zen5-apple-silicon-2026.md) for **`id`**, **`fleet`**, **`Roc`**, and **Wasm**.

---

## 1. Executive Summary & Architectural Verdict

As of **December 2026 (`Rust 1.100.1` / `1.101.0`)**, Rust's SIMD story has a sharp split between **low-level intrinsics** and **high-level portable vectors**:

1. **`std::arch` Intrinsics Are Stable (Including AVX-512)**: x86_64 SSE through **AVX-512** (stabilized in Rust `1.89`, Aug 2025), AArch64 **NEON**, and **`wasm32` `simd128`** are all usable on stable Rust today ([`r/rust` AVX-512 `1.89`](https://www.reddit.com/r/rust/comments/1l5yf3b/a_plan_for_simd/); [Hacker News — State of Rust SIMD, Josh Triplett](https://news.ycombinator.com/item?id=45826348)).
2. **`std::simd` (`#![feature(portable_simd)]`) Remains Nightly-Only**: Despite wide nightly adoption (e.g., `rustyjson 0.4.2`, Dec 2026), stabilization remains blocked on swizzle APIs, scatter/gather, mask element types, and `LaneCount` trait partitioning ([`rust-lang/portable-simd#364`](https://github.com/rust-lang/portable-simd/issues/364); [`rustyjson 0.4.2` Changelog, Dec 25, 2026](https://hex.pm/packages/rustyjson/0.4.2/changelog); [High-Performance Rust Guide, Dec 2026](https://www.skillsdirectory.com/skills/avbel-rust-high-performance)).
3. **Zero Language-Level Dynamic Dispatch**: Even if `std::simd` stabilizes, it compiles for a single compile-time target unless paired with runtime CPU feature dispatch (`is_x86_feature_detected!`) at an outer loop boundary.

For **`id`**, **`fleet`**, **`Roc`**, and **Nix/Wasm** builds:

- **Do NOT depend on `#![feature(portable_simd)]`** in stable workspaces—keep Nix and Cargo toolchains strictly on stable Rust.
- **Standardize on `pulp 0.22.3` (`no_std`, `7.4M` downloads) or `fearless_simd 1.2`** for safe, runtime-dispatched SIMD kernels (dispatch **once** outside the hot loop into an `#[inline(always)]` generic body).
- **Use `wide 1.7` only when compile-time target features suffice** (e.g., `wasm32` built with `+simd128` or Nix packages targeting a known `-C target-cpu` microarchitecture).
- **Never rely on LLVM auto-vectorization for floating-point reductions** (IEEE-754 non-associativity blocks vectorization unless explicit SIMD or algebraic float operations are used); verify hot kernels with **`cargo asm`** (check for packed `vaddps`/`ymm`/`zmm`, zero `panic_bounds_check`, and zero `vgather*`).

---

## 2. Comparison Matrix: Rust SIMD Abstraction Layers (Dec 2026)

| Crate / Feature                   | Stable Rust?                       | Runtime CPU Dispatch                        | `no_std` / Wasm        | Primary Strengths & Trade-Offs                                                                                   | Fit for `id` / `fleet` / `Roc`                          |
| :-------------------------------- | :--------------------------------- | :------------------------------------------ | :--------------------- | :--------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------ |
| **`pulp 0.22.3`**                 | **Yes**                            | **Built-in** (x86 AVX2/AVX-512, NEON)       | **Yes** (`no_std`)     | Standard dynamic-dispatch layer (`faer` ecosystem); `7.4M` downloads ([Lib.rs](https://lib.rs/hardware-support)) | **Default** for server/desktop multi-arch kernels       |
| **`fearless_simd 1.2`**           | **Yes**                            | **Built-in**                                | Yes                    | Linebender safe portable SIMD with ergonomic token-based dispatch                                                | **Strong alternative** for graphics/2D/UI kernels       |
| **`wide 1.7`**                    | **Yes**                            | **None** (compile-time only)                | Yes (`wasm32-simd128`) | Simple fixed-width types (`f32x4`/`f32x8`); requires external dispatch (`multiversion`) on x86_64                | Good for fixed-target Wasm or single-arch Nix builds    |
| **`std::simd` (`portable-simd`)** | **No** (nightly-only)              | None (pair with `is_x86_feature_detected!`) | Yes                    | Zero-`unsafe` stdlib API, but blocked on swizzle/scatter-gather/masks (`#364`)                                   | **Avoid** in stable repos until stabilized              |
| **Raw `std::arch` intrinsics**    | **Yes** (SSE..AVX-512, NEON, Wasm) | Manual (`#[target_feature]` + `unsafe`)     | Yes                    | Maximum control, but verbose per-ISA duplication; SVE/SME still unstable                                         | Reserve for narrow crypto/hash hot loops (e.g., BLAKE3) |

---

## 3. Sources & References

1. [GitHub — `rust-lang/portable-simd#364`: Critical Issues Before Stabilization](https://github.com/rust-lang/portable-simd/issues/364) — Verified stabilization blockers (`LaneCount`, swizzle, scatter/gather, mask types, API partitioning) and lack of built-in runtime dispatch.
2. [Lib.rs — Hardware Support (`pulp 0.22.3`)](https://lib.rs/hardware-support) — Verified `pulp 0.22.3`, `no_std`, and `7.4M` downloads.
3. [Skills Directory — High-Performance Rust (Dec 6, 2026)](https://www.skillsdirectory.com/skills/avbel-rust-high-performance) — Verified `std::simd` still nightly-only as of Rust `1.100`/`1.101`, stable recommendations (`fearless_simd 1.2`, `pulp 0.22`, `wide 1.7`), and `cargo asm` verification checklist.
4. [Hex.pm — `rustyjson 0.4.2` Changelog (Dec 25, 2026)](https://hex.pm/packages/rustyjson/0.4.2/changelog) — Verified real-world nightly `std::simd` adoption avoiding swizzle/scatter-gather blockers.
5. [Hacker News — The State of SIMD in Rust (Nov 5, 2025)](https://news.ycombinator.com/item?id=45826348) — Verified Josh Triplett commentary on `std::arch` stability vs. `std::simd` API surface stabilization bar and IEEE-754 float auto-vectorization limits.

### Related Sibling Catalog References

- [Google Highway `1.4.0` (SVE, I8MM, AVX10.2, NUMA Topology) & Rust `pulp` (2026)](./google-highway-140-sve-i8mm-avx102-numa-topology-and-rust-pulp-2026.md)
- [OxiBLAS, `faer` & `OpenBLAS` Dynamic Arch on Zen 5 & Apple Silicon (2026)](./oxiblas-faer-and-openblas-dynamic-arch-zen5-apple-silicon-2026.md)
- [Binaryen `wasm-opt` `125`–`134a`: Wasm 3.0, Wide Arithmetic & FP16 SIMD](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)
