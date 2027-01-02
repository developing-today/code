# Eigen Dec 2026 Zen 5 BLAS/LAPACK Quantitative Profile & `scipy-openblas32` 0.3.34.481.8 Android/Provenance Delta

**Last verified:** 2027-01-01
**Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b225-v1`)
**Repository base:** `c265b1ce6b78cb175bf0bb6140669f1b5582d982`
**Scope:** Quantitative operation-by-operation analysis of Eigen's December 2026 AMD Zen 5 BLAS/LAPACK benchmark suite (call overhead, unvectorized `NRM2`, oneMKL generic AMD fallback, `?dotc` Fortran ABI portability caveat, and `GEEV`/`GEQP3` crossovers) alongside the `scipy-openblas32` `0.3.34.481.8` (Dec 24, 2026) Android API 24+ wheels and PyPI publish provenance attestations.

## Why This Additive Entry Exists

Earlier catalog entries noted the headline `DYNAMIC_ARCH` `Cooperlake` kernel selection mismatch inside [OpenBLAS dynamic-arch woes, Fil-C L3 race fixes, and Eigen Dec 2026 Zen 5 benchmarks](openblas-dynamic-arch-woes-fil-c-l3-race-fixes-and-eigen-dec-2026-zen5-blas-lapack-benchmarks-2026.md) and [OxiBLAS, faer, and OpenBLAS dynamic-arch on Zen 5 & Apple Silicon](oxiblas-faer-and-openblas-dynamic-arch-zen5-apple-silicon-2026.md), but did not record the full single-threaded BLAS/LAPACK crossover table, call-overhead floors, `NRM2` gap, or Fortran complex-return ABI caveat from the full benchmark page. Rust `1.101.0` (Dec 24, 2026) is already covered in [Rust 1.101 Dec 2026 release audit](rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md) and is intentionally not duplicated here.

## Eigen vs. BLAS/LAPACK on AMD Zen 5 (Dec 2026)

Source: [Eigen vs. BLAS/LAPACK, AMD Zen 5](https://libeigen.gitlab.io/benchmarks/2026-09-zen5-blas-lapack/)

### Testbed & Arms

- **Host:** AMD Ryzen AI MAX+ 395 w/ Radeon 8060S (Zen 5 "Strix Halo"), 16c/32t, L1d 48 KiB, L2 1 MiB/core, L3 32 MiB (guest), Ubuntu 26.04.1 LTS under WSL2 (Hyper-V), Linux `6.18.58.1` (Eigen & Dec library runs) / `6.18.54.1` (Oct library runs).
- **Compiler & Flags:** GCC `15.2.0`, `-O3 -DNDEBUG -mavx512dq -mfma`, C++17 (Ubuntu 26.04 GCC 15.2 targets `x86-64-v3` by default).
- **Threading & Harness:** Strictly single-threaded (`OPENBLAS_NUM_THREADS=MKL_NUM_THREADS=BLIS_NUM_THREADS=OMP_NUM_THREADS=1`), Google Benchmark, 10 reps ≥ 0.2 s (3 reps > 10¹⁰ flops), pinned via `taskset` under a fleet-quiet lease.
- **Arms compared:**
  - **Eigen master** `9db164700` (`5.0.1-dev`, harness `!2903`, Dec 14–15, 2026)
  - **OpenBLAS `0.3.32`** (Ubuntu pkg, `DYNAMIC_ARCH`, OpenMP, runtime-selected `Cooperlake` kernel, reference LAPACK)
  - **Intel oneMKL `2025.3`** (Build `20251007`, sequential LP64, generic non-AVX-512 path on AMD)
  - **AMD AOCL `5.2.0`** (Build `20251223`, AOCL-BLIS `libblis-mt` + AOCL-libFLAME)

### Quantitative Results

| Operation / Regime                             | Eigen (`5.0.1-dev`)                                    | OpenBLAS `0.3.32`  | AMD AOCL `5.2.0`               | Intel oneMKL `2025.3` | Notes / Takeaway                                                         |
| ---------------------------------------------- | ------------------------------------------------------ | ------------------ | ------------------------------ | --------------------- | ------------------------------------------------------------------------ |
| `GEMM` (`n = 1024`, double / float)            | **149 / 307 GFLOP/s**                                  | 122 / 287 GFLOP/s  | 93 / 284 GFLOP/s               | 68 / 135 GFLOP/s      | Eigen leads double at `n=1024`; oneMKL hits generic non-AVX-512 AMD path |
| `DOT` double call overhead (`n = 2`)           | **0.52 ns/call**                                       | 3.9 ns/call        | 8.7 ns/call                    | 4.2 ns/call           | Inlined Eigen avoids ~7.5–16.7× dynamic BLAS call overhead               |
| `AXPY` double (`n = 2..32`)                    | 3.0–4.3 ns floor (0.8–1.5 ns cycling 64 vecs)          | —                  | —                              | —                     | Store-forwarding / latency floor at tiny sizes                           |
| `NRM2` (`stableNorm()` vs `?nrm2`, double)     | **2.0–5.1× OpenBLAS**, **4.0–10.5× oneMKL** (`n > 16`) | ~5.0 GFLOP/s       | Vectorized (Eigen `0.96–2.9×`) | ~2.5 GFLOP/s          | `NORM` (`x.norm()`, not overflow-safe) is `6.5–44×` OpenBLAS/oneMKL      |
| Small `GEMM` double (`n ≤ 16` geomean)         | Baseline (1.0×)                                        | **1.48× slower**   | **2.87× slower**               | **3.78× slower**      | Register-blocked inline paths dominate tiny matrices                     |
| Medium-small `GEMM` double (`n = 24–128`)      | 126–153 GFLOP/s                                        | Eigen `1.03×`      | Eigen `1.02×`                  | Eigen `2.50×`         | Convergence with tuned OpenBLAS/AOCL                                     |
| `SYTRF` (Bunch-Kaufman, double, `n > 16`)      | **1.04–2.41× faster**                                  | —                  | —                              | —                     | Beats all three BLAS/LAPACK arms                                         |
| `PSTRF` (`LDLT` vs `?pstrf`, double, `n > 16`) | **1.16–2.47× faster**                                  | —                  | —                              | —                     | Consistent lead across tested sizes                                      |
| `GELS` (double)                                | **0.96–2.95×**                                         | —                  | —                              | —                     | Broad parity-to-lead                                                     |
| `TRMM` (double, `m = 1536..4096`)              | 113–123 GFLOP/s                                        | Eigen `0.98–1.06×` | Eigen `0.88–0.92×`             | —                     | Order `2–4` is `2.2–3.7×` OpenBLAS                                       |
| Single-RHS `GETRS` / `POTRS` (double)          | **1.03–2.52×** / **1.1–5.95×**                         | —                  | —                              | —                     | Strong advantage for small/single-RHS solves                             |
| `GEEV` (double, `n = 192–1024`)                | 12.7 GFLOP/s (`n=1024`)                                | **36.6 GFLOP/s**   | —                              | —                     | Eigen trails (`0.58–0.81×`)                                              |
| `GEQP3` (double, `4096×4096`)                  | 6.0 GFLOP/s                                            | **13.9 GFLOP/s**   | **14.1 GFLOP/s**               | —                     | Eigen trails (`0.43×`)                                                   |

### Key ABI & Performance Engineering Findings

1. **Fortran complex-return ABI (`?dotc`) remains non-portable:** The Eigen benchmark suite explicitly tested `DOT` on real scalars only because the Fortran complex-return ABI differs across library builds, meaning `?dotc` is not portably callable across arbitrary BLAS shared libraries. This reinforces the need for explicit C-wrapper / return-by-out-parameter shims at any Rust, Zig, or Roc FFI boundary calling external BLAS `.so`/`.dll` artifacts.
2. **Dynamic call overhead dominates sub-32-element Level 1/2/3 ops:** Calling into a dynamic BLAS library costs ~3.9–8.7 ns per `DOT` call even before useful work, versus 0.52 ns inlined. Pure-header or native Rust/Zig microkernels (compare [faer 0.24.4 vs OpenBLAS 0.3.33](faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md), [colmat 0.3.6 and threadteam-rs](colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md), and [LIBXSMM 2.0 TPP](libxsmm-20-tpp-2025-2026-jit-small-gemm-avx512-amx-arm64-sme-tpp-mlir-wx-abi-and-vs-openblas-0334-blis-21-and-faer-for-fleet-and-nix-2026.md)) eliminate this floor completely.
3. **Unvectorized `dnrm2` / reference LAPACK penalties:** Ubuntu's OpenBLAS `0.3.32` package ships reference LAPACK and hits ~5.0 GFLOP/s on `dnrm2` (oneMKL ~2.5 GFLOP/s), whereas AOCL vectorizes `dnrm2` cleanly. Vendor-dispatch fallbacks (oneMKL on AMD Zen 5) can silently halve `GEMM` throughput relative to AVX-512-enabled Eigen or OpenBLAS.
4. **Heavy LAPACK crossovers still favor tuned libraries:** `GEEV` (nonsymmetric eigendecomposition) and large `GEQP3` (column-pivoted QR at `4096×4096`) show `2.3–2.9×` advantages for OpenBLAS/AOCL over Eigen master.

## `scipy-openblas32` `0.3.34.481.8` (Dec 24, 2026)

Source: [scipy-openblas32 on PyPI](https://pypi.org/project/scipy-openblas32/)

- **Release:** `0.3.34.481.8`, published December 24, 2026.
- **Supply-chain provenance:** All 14 release files carry PyPI GitHub Actions publish provenance attestations.
- **Platform matrix:** Includes Windows `x86-64` / `ARM64` (`5.3 MB`), `musllinux` `x86_64` / `aarch64` (`8.1` / `9.3 MB`), macOS `10.13+` `x86_64` (`8.0 MB`), and **Android API 24+ wheels** (`android_24_x86_64` at `6.0 MB` and `android_24_arm64_v8a` at `5.2 MB`).
- **Relevance to Lane 3:** Gives a compact, provenance-attested OpenBLAS `0.3.34` binary baseline for Android API 24+ packaging comparisons alongside [Kotlin Multik 0.4.0 Android 16 KiB OpenBLAS AAR](kotlin-multik-040-dec-2026-android-16kb-openblas-aar-lapack-without-libgfortran-jni-threadpool-and-150x-keengine-vs-faer-uniffi-2026.md) and [OpenBLAS 0.3.34, BLIS, and Apple Accelerate SME refresh](openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md).

## Related Catalog Entries

- [OpenBLAS dynamic-arch woes, Fil-C L3 race fixes, and Eigen Dec 2026 Zen 5 benchmarks](openblas-dynamic-arch-woes-fil-c-l3-race-fixes-and-eigen-dec-2026-zen5-blas-lapack-benchmarks-2026.md)
- [OxiBLAS, faer, and OpenBLAS dynamic-arch on Zen 5 & Apple Silicon](oxiblas-faer-and-openblas-dynamic-arch-zen5-apple-silicon-2026.md)
- [faer 0.24.4 vs OpenBLAS 0.3.33 pure-Rust SIMD microkernels](faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
- [OpenBLAS 0.3.34, BLIS, and Apple Accelerate SME BLAS refresh](openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md)
- [colmat 0.3.6 and threadteam-rs Dec 2026 caller-owned thread teams](colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md)
- [BLIS 2.1 plugins, control trees, and Rust numerical crates](blis-21-jun-2026-plugins-control-trees-mixed-precision-osdi26-avx512-fp8-gemv-and-rust-numerical-crates-faer-nalgebra-rustfft-for-fleet-and-nix-2026.md)
- [LIBXSMM 2.0 TPP JIT small-GEMM vs OpenBLAS 0.3.34, BLIS 2.1, and faer](libxsmm-20-tpp-2025-2026-jit-small-gemm-avx512-amx-arm64-sme-tpp-mlir-wx-abi-and-vs-openblas-0334-blis-21-and-faer-for-fleet-and-nix-2026.md)
- [Kotlin Multik 0.4.0 Android 16 KiB OpenBLAS AAR](kotlin-multik-040-dec-2026-android-16kb-openblas-aar-lapack-without-libgfortran-jni-threadpool-and-150x-keengine-vs-faer-uniffi-2026.md)
- [Rust 1.101 Dec 2026 release audit](rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)

## Follow-Up Queue

1. **ZLS `0.17.1` (Dec 15, 2026):** Check Zig Language Server release notes and compatibility with Zig `0.17.x`.
2. **Eigen Dec 2026 sibling architecture pages:** Pull Apple M4 SME, NVIDIA Grace / Vera, and Raspberry Pi 5 benchmark pages if published under `https://libeigen.gitlab.io/benchmarks/`.
3. **Android 16 KiB ELF alignment audit of `scipy-openblas32` `0.3.34.481.8`:** Verify `PT_LOAD` segment alignment inside `android_24_arm64_v8a` and `android_24_x86_64` wheels vs. Kotlin Multik `0.4.0`'s 16 KiB AAR.
