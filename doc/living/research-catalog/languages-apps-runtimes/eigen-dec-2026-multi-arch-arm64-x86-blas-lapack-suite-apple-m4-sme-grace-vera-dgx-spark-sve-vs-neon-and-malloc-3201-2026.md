# Eigen Dec 2026 Multi-Arch BLAS/LAPACK Suite: Apple M4 SME, Grace/DGX Spark SVE-vs-NEON Regression, Vera & `eigen#3201` Malloc Cliff

**Last verified:** 2027-01-01
**Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b226-v1`)
**Repository base:** `8e79abe02e163db783b886b30c089bc407b61cde`
**Scope:** Strictly additive catalog entry advancing the `b225` follow-up queue across Eigen's 14-page December 2026 cross-architecture BLAS/LAPACK benchmark suite—covering Intel Core Ultra 9 285HX, Apple M4 (SME vs. NEON), NVIDIA DGX Spark GB10, Grace (Neoverse V2), Vera (Vera Rubin NVL72), and Raspberry Pi 5 (64-bit / 32-bit `armhf`)—with emphasis on SVE-128 vs. NEON regressions, dynamic BLAS call-overhead floors, `libeigen/eigen#3201` glibc malloc packing-buffer page faults, and Arm64/AArch32 compiler-flag traps.

## Why This Additive Entry Exists

Our earlier Zen 5 entry ([Eigen Dec 2026 Zen 5 BLAS/LAPACK quantitative profile & `scipy-openblas32` 0.3.34.481.8](eigen-dec-2026-zen5-blas-lapack-quantitative-profile-dot-call-overhead-nrm2-gap-fortran-abi-and-scipy-openblas32-0334-android-2026.md)) captured AMD Ryzen AI MAX+ 395 numbers and queued Eigen's sibling architecture pages. None of the **Intel Core Ultra 9 285HX**, **NVIDIA Grace**, **DGX Spark GB10**, **Vera**, or **SVE-128 vs. NEON** geomeans were recorded on `BASE_SHA`.

## Full December 2026 Benchmark Matrix

Source: [Eigen Benchmarks Index](https://libeigen.gitlab.io/benchmarks/).

| Platform                                                               | Target / ISA                                                       | Eigen Master                                  | Libraries Compared                                                                                   | Page Link                                                                                                                                                                    |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------ | --------------------------------------------- | ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Intel Core Ultra 9 285HX** (8P+16E, L1d 48 KiB, L2 3 MiB, L3 36 MiB) | AVX2 / FMA / AVX-VNNI (no AVX-512)                                 | `9b0d92112` (index) / `9db164700` (Dec 14–15) | OpenBLAS `0.3.32` (`Haswell`), Intel oneMKL `2026.2` (`20260915`), BLIS `2.1` (`haswell`, BLAS only) | [285HX AVX2](https://libeigen.gitlab.io/benchmarks/2026-12-intel-core-ultra-9-285hx-blas-lapack/)                                                                            |
| **Intel Xeon Gold 6444Y**                                              | AVX-512 (Sep 2026 baseline)                                        | `ab4f7316d`                                   | OpenBLAS `0.3.26`, oneMKL `2025.3`, BLIS `2.1` (BLAS only)                                           | Index                                                                                                                                                                        |
| **AMD Zen 5 (Ryzen AI MAX+ 395)**                                      | AVX-512 & AVX2                                                     | `9b0d92112` / `9db164700`                     | OpenBLAS `0.3.32`, oneMKL `2025.3`, AMD AOCL `5.2.0`                                                 | [Zen 5 AVX-512](https://libeigen.gitlab.io/benchmarks/2026-09-zen5-blas-lapack/)                                                                                             |
| **Apple M4 (Mac mini `Mac16,10`)** (4P+6E, 24 GiB unified, no L3)      | SME2 (512-bit SVL, `FEAT_SME_F64F64`, no non-streaming SVE) & NEON | `9b0d92112`                                   | Apple Accelerate, ArmPL `26.07`, OpenBLAS `0.3.34` (`vortexm4`, Homebrew)                            | [M4 SME](https://libeigen.gitlab.io/benchmarks/2026-09-apple-m4-blas-lapack-sme/), [M4 NEON](https://libeigen.gitlab.io/benchmarks/2026-09-apple-m4-blas-lapack-neon/)       |
| **NVIDIA DGX Spark (GB10)** (10 Cortex-X925 + 10 Cortex-A725)          | NEON & SVE-128                                                     | `e3f94bc44`                                   | ArmPL `26.07`, NVPL `26.10`, OpenBLAS `0.3.34`                                                       | [DGX Spark NEON](https://libeigen.gitlab.io/benchmarks/2026-10-dgx-spark-blas-lapack-neon/), [SVE](https://libeigen.gitlab.io/benchmarks/2026-10-dgx-spark-blas-lapack-sve/) |
| **NVIDIA Grace (Neoverse V2, GB200 NVL4)**                             | NEON & SVE-128                                                     | `e3f94bc44`                                   | ArmPL `26.07`, NVPL `26.10`, OpenBLAS `0.3.34`                                                       | [Grace SVE](https://libeigen.gitlab.io/benchmarks/2026-09-grace-blas-lapack-sve/)                                                                                            |
| **NVIDIA Vera (88-core Vera Rubin NVL72)**                             | NEON & SVE-128 (Dec 16, 2026, 75 runs / 9.9 h)                     | `e3f94bc44`                                   | ArmPL `26.07`, NVPL `26.10`, OpenBLAS `0.3.34`                                                       | [Vera NEON](https://libeigen.gitlab.io/benchmarks/2026-12-vera-blas-lapack-neon/)                                                                                            |
| **Raspberry Pi 5 (Cortex-A76)**                                        | 64-bit NEON & 32-bit `armhf`                                       | `9b0d92112`                                   | OpenBLAS `0.3.34`, ArmPL `26.07` (64-bit)                                                            | [RPi 5](https://libeigen.gitlab.io/benchmarks/2026-10-raspberry-pi5-blas-lapack/)                                                                                            |

## Key Verified Findings Across Architectures

### 1. SVE-128 Actually Trails NEON on Both NVIDIA Arm CPUs

Across all **882 benchmark cells**, compiling Eigen with `-msve-vector-bits=128 -DEIGEN_ARM64_USE_SVE` is **slower on average** than default Armv8-A NEON:

- **DGX Spark GB10 (Cortex-X925):** geomean `SVE / NEON` = **`0.96`** (`236` cells >5% slower under SVE vs. `92` cells >5% faster).
- **Grace (Neoverse V2):** geomean `SVE / NEON` = **`0.94`** (`380` cells >5% slower under SVE vs. `38` cells >5% faster).
- On Grace, `EigenSolver` (`GEEV` double) plateaus at `7–8 GFLOP/s` from `n = 128` upward while tuned libraries climb to `24–31 GFLOP/s` at `n = 1024`—mirroring the `GEEV` gap already documented on Zen 5.

### 2. Dynamic BLAS Call-Overhead Floor (`DOT`, double, `n = 2`)

Small-vector Level-1 BLAS calls across dynamic library boundaries pay a steep fixed floor compared with inlined kernels:

| Platform                  | Eigen (inlined) | OpenBLAS `0.3.34`          | ArmPL `26.07` | Apple Accelerate | NVPL `26.10`   |
| ------------------------- | --------------- | -------------------------- | ------------- | ---------------- | -------------- |
| **Apple M4 (SME build)**  | `0.69 ns`       | **`12.4 ns`** (`vortexm4`) | `4.9 ns`      | `2.7 ns`         | —              |
| **Apple M4 (NEON build)** | **`0.46 ns`**   | **`12.4 ns`**              | —             | —                | —              |
| **DGX Spark GB10 (NEON)** | **`0.64 ns`**   | `3.09 ns`                  | `4.37 ns`     | —                | **`15.54 ns`** |

On DGX Spark, calling into `NVPL 26.10` for a 2-element double dot product is **~24× slower** than an inlined kernel; on Apple M4, Homebrew OpenBLAS `0.3.34` is **~18–27× slower**.

### 3. `libeigen/eigen#3201`: Per-Call Packing-Buffer Page-Fault Cliff

On DGX Spark (`SVE` build, `n = 192`), both precisions drop **16–26%** (`59 GFLOP/s` double vs. `78` at `n = 160` and `80` at `n = 200`). The benchmark notes isolate the cause in double precision to **page faults on per-call packing buffers**—not the compute kernel itself—recovering to **`79 GFLOP/s`** once `glibc` `malloc` thresholds are tuned (`libeigen/eigen#3201`).

### 4. Compiler-Flag & ISA Traps

- **Apple M4 silent NEON fallback:** M4 implements SME2 with a 512-bit streaming vector length and `FEAT_SME_F64F64`, with **no non-streaming SVE**. Without `-mcpu=apple-m4`, `__ARM_FEATURE_SME2` is undefined and builds silently compile NEON kernels only.
- **AArch32 (`armhf`) double-precision cliff:** On Raspberry Pi 5 running 32-bit `armhf`, NEON has **no double-precision lanes**, forcing Eigen's double-precision kernels to scalar.

## Relevance to `developing-today/code`, Rust/Zig/Roc & Fleet

1. **Do not assume `-msve-vector-bits=128` wins on Arm64:** Benchmark NEON vs. SVE-128 on actual target cores before enabling SVE flags in Nix, Rust (`pulp`/`faer`), or Zig builds (compare [faer 0.24.4 vs OpenBLAS 0.3.33](faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md) and [Google Highway 1.4.0](google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026.md)).
2. **Watch `glibc` `mmap`/trim thresholds for transient packing buffers:** Any Rust/C++/Zig linear-algebra kernel allocating per-call scratch buffers around ~192×192–512×512 (`~288 KiB`+) can hit the same `mmap`/`munmap` page-fault cliff seen in `eigen#3201`. Reuse caller-owned scratch arenas (matching `faer`'s `MemStack` pattern).
3. **Avoid dynamic BLAS calls at small sizes across ABI boundaries:** The `12.4–15.5 ns` fixed call overhead on M4/GB10 reinforces keeping `n ≤ 32` ops inlined inside native Rust/Zig/Roc code rather than crossing a DLL/FFI boundary into OpenBLAS, ArmPL, or NVPL.

## Related Catalog Entries

- [Eigen Dec 2026 Zen 5 BLAS/LAPACK quantitative profile & `scipy-openblas32` 0.3.34.481.8](eigen-dec-2026-zen5-blas-lapack-quantitative-profile-dot-call-overhead-nrm2-gap-fortran-abi-and-scipy-openblas32-0334-android-2026.md)
- [OpenBLAS 0.3.30–0.3.33 WASM128, Apple M4 SME & dynamic-arch](openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026.md)
- [OpenBLAS 0.3.34, BLIS & Apple Accelerate SME BLAS refresh](openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md)
- [OpenBLAS 0.3.34–0.3.35 Zen 5, Apple M `ssyrk` & LLVM AVX-512 refresh](openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh.md)
- [faer 0.24.4 vs OpenBLAS 0.3.33 pure-Rust SIMD microkernels](faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
- [Google Highway 1.4.0 length-agnostic SIMD runtime dispatch](google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026.md)
- [Android 16 KB page size enforcement (2025–2027) & NDK r28 alignment](android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)

## Follow-Up Queue

1. **Pull full `2026-12-intel-core-ultra-9-285hx-blas-lapack` & `2026-12-vera-blas-lapack-neon` tables:** Extract concrete `GEMM`/`GEEV`/`GEQP3` GFLOP/s ratios once indexed.
2. **Track `libeigen/eigen#3201` fix:** Check whether Eigen switches transient packing buffers to a thread-local arena or recommends explicit allocator tuning.
3. **Android Feb 1, 2027 16 KB enforcement reminder:** Confirm all shipped native `.so` dependencies in `id` and ROC Arcade pass `llvm-readelf -Wl` (`PT_LOAD` and `GNU_RELRO` alignment) ahead of the Feb 1, 2027 Google Play update block.
