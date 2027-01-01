# Pure-Rust BLAS/LAPACK (`OxiBLAS 0.2.4` & `gemmkit 0.1.x`) vs. `faer 0.24.4` & `OpenBLAS 0.3.31` (2025–2026): AArch64 NEON/SME2, `wasm32-simd128` & `#[no_mangle]` CBLAS Symbol-Collision Hazards for `id`, `fleet`, and Android

- **Catalog lane**: Languages, Apps & Runtimes (Lane 3)
- **Batch**: `research-library-lane3-b199-v1`
- **Status**: `r2` deep-dive reference (verified against `cool-japan/oxiblas`, `tensor4all/tenferro-rs#1660` Aug 2026 audit, `lib.rs/crates/faer` `0.24.4`, and `OpenBLAS 0.3.31` Changelog as of December 2026)
- **Scope**: **`OxiBLAS` (`0.2.4` → `0.3.0`, SciRS2 pure-Rust BLAS/LAPACK)** and **`gemmkit` (`0.1.x`)** — addressing `faer 0.24.4`'s Codeberg bus-factor & missing AArch64 NEON GEMM kernels, Rust's `stdarch` SVE/SME stabilization bottleneck, and `OxiBLAS`'s `#[no_mangle]` CBLAS symbol-hijacking ABI hazard — contrasted against [`faer 0.24.4` vs. `OpenBLAS 0.3.33`](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md), [OpenBLAS `0.3.34`, BLIS & Apple Accelerate SME](./openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md), [`colmat 0.3.6` & `threadteam-rs`](./colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md), and [Kotlin `Multik 0.4.0` Android 16 KB OpenBLAS AAR](./kotlin-multik-040-dec-2026-android-16kb-openblas-aar-lapack-without-libgfortran-jni-threadpool-and-150x-keengine-vs-faer-uniffi-2026.md) for **`id`**, **`fleet`**, **Android**, and **Wasm**.

---

## 1. Executive Summary & Architectural Verdict

Pure-Rust linear algebra hit an architectural inflection point in 2026. While **`faer 0.24.4`** (Jun 24, 2026; 812K+ monthly downloads) proved pure-Rust fused SVD/EVD decompositions can rival or beat OpenBLAS on x86_64, an **August 2026 backend audit (`tenferro-rs#1660`)** highlighted two major production risks: (1) single-maintainer bus factor after development moved to Codeberg, and (2) **`faer 0.24` has no hand-tuned AArch64 NEON GEMM kernels** (`private-gemm-x86` is x86_64-only; pre-0.22 NEON kernels were removed, leaving ARM64 on a portable BLIS-style fallback) ([`tenferro-rs#1660`, Aug 12, 2026](https://github.com/tensor4all/tenferro-rs/issues/1660); [`Lib.rs faer 0.24.4`](https://lib.rs/crates/faer)).

Two newer pure-Rust crates now target that AArch64 + `wasm32-simd128` gap:

1. **`OxiBLAS` (`cool-japan/oxiblas`, `0.2.4` → `0.3.0`)**: Pure-Rust BLAS/LAPACK + multifrontal sparse + `einsum` for SciRS2, supporting **x86_64 (SSE4.2/AVX2/AVX-512F)**, **AArch64 NEON**, **`wasm32` `SIMD128`**, and experimental **AArch64 `sme2`** (512-bit SVL for Apple M4+, tested mostly under QEMU), with `#![no_std]` + `alloc` in core crates ([`cool-japan/oxiblas`](https://github.com/cool-japan/oxiblas)).
2. **`gemmkit` (`0.1.x`)**: Focused pure-Rust GEMM kernel crate (`gemm`, `gemm_i8`, `gemm_cplx`) covering **x86_64 (AVX-512F/VNNI/BF16)**, **AArch64 NEON**, and **`wasm32 simd128`**, shipping a **zero-copy `faer` adapter** ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)).

For **`id`**, **`fleet`**, **Android**, and **Wasm**:

- **Keep `faer 0.24.4` behind an internal trait boundary** (never leak `faer` types across public APIs) and pair it with **`gemmkit`** if AArch64 NEON or `wasm32-simd128` GEMM throughput becomes a bottleneck.
- **Do NOT link `oxiblas-blas` into binaries that also link OpenBLAS/Accelerate/system CBLAS**: `oxiblas-blas` `0.2.4` exports **`#[no_mangle]` `cblas_*` symbols** directly in its rlib, creating a silent symbol-hijacking hazard across C/DLL boundaries!
- **For Apple Silicon (M4+) & heavy Linux servers**, continue delegating peak dense GEMM to **Apple Accelerate** (native AMX/SME2) or **OpenBLAS `>= 0.3.31`** (note: `0.3.31` on Jan 15, 2026 reverted a `0.3.30` matrix-partitioning race condition) ([OpenBLAS `Changelog.txt`](https://github.com/xianyi/OpenBLAS/blob/develop/Changelog.txt)).

---

## 2. Critical Failure Modes & ABI / Linking Hazards (2026)

- **`OxiBLAS 0.2.4` `#[no_mangle]` CBLAS Symbol Collision**:
  - `oxiblas-blas` exports unmangled `cblas_*` symbols inside its Rust rlib, so any binary linking both `oxiblas-blas` and another CBLAS provider (OpenBLAS, MKL, Accelerate) risks silent symbol hijacking or duplicate-symbol link failures.
  - Additionally, `oxiblas-ffi` (C FFI bindings) was **retired in `0.2.0`**, invalid arguments silently no-op (no `cblas_xerbla`), there is **no ILP64 (`_64`) API** (`cblas_i?amax` returns 32-bit `int`), and `#[repr(C)]` Rust enum parameters invoke UB if called from C with out-of-range values (breaking API fixes deferred to `0.3.0`) ([`cool-japan/oxiblas`](https://github.com/cool-japan/oxiblas)).
- **Rust `stdarch` AArch64 SVE / SME Stabilization Bottleneck**:
  - While x86 (SSE..AVX-512) and AArch64 NEON are stable in Rust (`1.61+`), **`stdarch` AArch64 SVE** has remained nightly-only for ~5 years, and **AArch64 SME** has no `stdarch` intrinsics at all—forcing crates like `OxiBLAS` to rely on raw `asm!` (`SMSTART`/`SMSTOP`) and QEMU emulation ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)).
- **OpenBLAS `0.3.30` Race Regression (`0.3.31` Patch Floor)**:
  - OpenBLAS **`0.3.31`** (Jan 15, 2026) explicitly reverted a `0.3.30` matrix-partitioning optimization that caused multithreaded race conditions and invalid results—never pin `0.3.30` in Nix/Docker builds ([OpenBLAS `Changelog.txt`](https://github.com/xianyi/OpenBLAS/blob/develop/Changelog.txt)).

---

## 3. Comparison Matrix: Rust & Native Dense Linear Algebra Backends (2026)

| Backend                  | Language / Build             | x86_64 SIMD                             | AArch64 / Wasm SIMD                               | CBLAS / DLL ABI Safety                                                | Fit for `id`, `fleet` & Android                                                                                                                                                                                  |
| :----------------------- | :--------------------------- | :-------------------------------------- | :------------------------------------------------ | :-------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`faer 0.24.4`**        | Pure Rust (MIT; Codeberg)    | **AVX2 / AVX-512** (`private-gemm-x86`) | Portable fallback (**no NEON kernels** in `0.24`) | Pure Rust (no C symbols)                                              | **Default** for hermetic Rust/Nix decompositions; wrap behind trait                                                                                                                                              |
| **`gemmkit 0.1.x`**      | Pure Rust (GEMM-only)        | **AVX2 / AVX-512 / VNNI / BF16**        | **AArch64 NEON + `wasm32-simd128`**               | Pure Rust + zero-copy `faer` adapter                                  | **Best** pure-Rust GEMM drop-in for Android ARM64 & Wasm                                                                                                                                                         |
| **`OxiBLAS 0.2.4`**      | Pure Rust (`no_std`+`alloc`) | SSE4.2 / AVX2 / AVX-512F                | **NEON + `wasm32-simd128`** + exp. `sme2`         | **Hazard**: `#[no_mangle]` `cblas_*`; no ILP64; `0.3.0` break pending | **Watch until `0.3.0`**; never mix with CBLAS in one binary                                                                                                                                                      |
| **`OpenBLAS >= 0.3.31`** | C / Fortran / ASM            | Full AVX2 / AVX-512                     | Full NEON / SVE                                   | Standard CBLAS/LAPACK (avoid `0.3.30`)                                | **Default** for heavy native Linux compute & Android AARs ([sibling](./kotlin-multik-040-dec-2026-android-16kb-openblas-aar-lapack-without-libgfortran-jni-threadpool-and-150x-keengine-vs-faer-uniffi-2026.md)) |
| **Apple Accelerate**     | Proprietary macOS/iOS        | —                                       | **Native AMX / SME2** (>2× `faer` default on M1+) | System framework                                                      | **Default** on macOS/iOS hosts ([sibling](./openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md))                                                                                                   |

---

## 4. Sources & References

1. [GitHub — `cool-japan/oxiblas`](https://github.com/cool-japan/oxiblas) — Verified `OxiBLAS` `0.2.4` architecture, x86_64/NEON/`wasm32-simd128`/experimental `sme2` backends, `oxiblas-ffi` retirement, `#[no_mangle]` `cblas_*` symbol collision risk, lack of ILP64, and `0.3.0` breaking fixes.
2. [GitHub — `tensor4all/tenferro-rs#1660`: CPU Linalg Backend Strategy (Aug 12, 2026)](https://github.com/tensor4all/tenferro-rs/issues/1660) — Verified `faer 0.24` Codeberg single-maintainer status, removal of pre-0.22 NEON kernels, `gemmkit 0.1.x` NEON/`wasm32-simd128` + zero-copy `faer` adapter, and Rust `stdarch` SVE/SME stabilization status.
3. [Lib.rs — `faer 0.24.4`](https://lib.rs/crates/faer) — Verified `0.24.4` release date (Jun 24, 2026), MSRV `1.84.0`, MIT license, and adoption metrics.
4. [GitHub — `OpenBLAS/Changelog.txt`](https://github.com/xianyi/OpenBLAS/blob/develop/Changelog.txt) — Verified `0.3.31` (Jan 15, 2026) revert of `0.3.30` matrix-partitioning race condition.

### Related Sibling Catalog References

- [`faer 0.24.4` vs. `OpenBLAS 0.3.33` (2025–2026): Pure-Rust SIMD Microkernels & Hermetic Nix/Wasm Builds](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
- [OpenBLAS `0.3.34`, BLIS & Apple Accelerate SME BLAS (2026 Refresh)](./openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md)
- [`colmat 0.3.6` & `threadteam-rs` (Dec 2026): Caller-Owned Thread Teams & LAPACK 3.12 Validation](./colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md)
- [Kotlin `Multik 0.4.0` (Dec 2026): Android 16 KB OpenBLAS AAR & LAPACK Without `libgfortran`](./kotlin-multik-040-dec-2026-android-16kb-openblas-aar-lapack-without-libgfortran-jni-threadpool-and-150x-keengine-vs-faer-uniffi-2026.md)
