# OpenBLAS `0.3.29`–`0.3.32` — `WASM128_GENERIC`, ARM64 SVE/Neoverse V3 & GCC 15 Fixes (2026 Refresh)

- **Slug**: `openblas-0329-to-0332-wasm128-arm64-sve-and-gcc15-fixes-2026-refresh`
- **Category**: Numerical Libraries, SIMD & ABI Boundaries
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [OpenBLAS `WASM128_GENERIC` & GCC 15 ARM64 Audit Starter](./openblas-wasm128-and-gcc15-arm64-audit-starter.md)
  - [Starter: `faer 0.24.4` Pure-Rust SIMD Linear Algebra vs. OpenBLAS](./starter-faer-0244-pure-rust-simd-linear-algebra-vs-openblas-for-nix-and-wasm-2026.md)
  - [Rust `io_uring` `compio` vs. `monoio` & `tokio` (Late 2026)](./rust-io-uring-compio-vs-monoio-and-tokio-late-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Across the **`0.3.29`–`0.3.32`** release cycle through late 2026, OpenBLAS shipped critical portability, correctness, and compiler-hygiene fixes directly relevant to Nix, ARM64 servers/handhelds, and WebAssembly ([OpenMathLib/OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases), [EasyBuild Release Notes, Oct 30, 2026](https://docs.easybuild.io/release-notes/)). Highlights include promoting WebAssembly to its own **`WASM` architecture and `WASM128_GENERIC` target**, working around a **serious GCC 15 miscompilation of the ARM64 `DDOT` kernel**, fixing `DYNAMIC_ARCH` performance/correctness gaps on ARM64 (non-SME `STRMM`/`SSYMM`, Neoverse V1/SVE `GEMV` accuracy, Neoverse N2 `SHGEMM`, Neoverse V3 autodetection, Windows on Arm), and repairing an internal C-fallback **`CDOT`/`ZDOT` ABI mismatch** plus a concurrent parallel `SYRK` race.

## 2. Key Technical Changes (`0.3.29` → `0.3.32`)

- **Dedicated WebAssembly Target (`WASM128_GENERIC`)**: Preliminary Wasm support was moved out of ad-hoc paths into its own `WASM` architecture and `WASM128_GENERIC` target, aligning OpenBLAS builds with 128-bit Wasm SIMD.
- **ARM64 Correctness & Modern Microarchitectures**:
  - **GCC 15 `DDOT` Miscompilation Workaround**: Worked around a serious GCC 15 miscompilation of the ARM64 `DDOT` kernel affecting most non-SVE targets and non-unit-stride SVE targets (also patched into EasyBuild's OpenBLAS `0.3.32` build in Oct 2026) ([EasyBuild](https://docs.easybuild.io/release-notes/)).
  - **Neoverse V1/N2/V3 & Cortex A75/A76**: Fixed `GEMV` numerical accuracy on Neoverse V1 / SVE targets, added an optimized `SHGEMM` (FP16) kernel for Neoverse N2, added autodetection for **Neoverse V3** (via V2 kernels) and Cortex A75/A76 in `DYNAMIC_ARCH` builds, and fixed broken `STRMM`/`SSYMM` when `DYNAMIC_ARCH` binaries run on non-SME hardware.
  - **Windows on Arm & Ninja**: Fixed `DYNAMIC_ARCH` builds on Windows on Arm and CMake Ninja builds.
- **ABI, Concurrency & Reference-LAPACK Fixes**:
  - Fixed an **ABI mismatch** in the internal `CDOT`/`ZDOT` complex dot-product routines used by C-fallback LAPACK builds (notorious across Fortran-vs-C complex return-value conventions).
  - Fixed non-serialized concurrent accesses to parallelized `SYRK`, narrowed `DYNAMIC_ARCH` vs. dedicated-target performance gaps by exposing additional CPU-specific parameters, fixed `?GESV` when `NRHS == 0`, and integrated Reference-LAPACK fixes (`?LARF1F`, `?ORM2R`, `?GETC2` loop-order speedup, NaN checks in `?GEEV`, and AddressSanitizer memory fixes).

## 3. Trade-Offs, Failure Modes & Limitations

- **Upgrade Churn & Kernel Regressions**: Production CI teams observed regressions or build failures across intermediate point releases (`0.3.30`/`0.3.31` build/Neoverse V1 reports in [#5735](https://github.com/OpenMathLib/OpenBLAS/issues/5735)), making it critical to pin tested releases (`0.3.32` + ARM64 DDOT patch) and run `utests` + CBLAS/LAPACK validation in Nix.
- **C/Fortran ABI & Dynamic Linking Overhead vs. Pure Rust**: When distributing small Wasm plugins or Rust CLIs where only dense linear algebra is needed, pure-Rust SIMD crates (`faer`) avoid Fortran/C complex-return ABI traps and `DYNAMIC_ARCH` dispatch bloat, whereas OpenBLAS remains the default for Python/NumPy/SciPy and full LAPACK workloads.

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm (`WASM128_GENERIC`)**: Enables consistent Wasm SIMD128 compilation via Emscripten/LLVM when full BLAS/LAPACK compatibility is required.
- **ARM64 Servers, Apple Silicon & Android**: Fixing GCC 15 `DDOT` and `DYNAMIC_ARCH` non-SME `STRMM`/`SSYMM` prevents silent numerical corruption on heterogeneous ARM64 fleets (AWS Graviton, Ampere, Android Cortex-A76+, Apple Silicon).

## 5. Concrete Relevance to `developing-today/code`

- **Nix & Homelab/Fleet Toolchains**: Any Nix closure upgrading to GCC 15 on `aarch64-linux` **must** carry the OpenBLAS ARM64 `DDOT` miscompilation workaround (pinned `>= 0.3.32` with patch verified) to prevent silent wrong answers in BLAS dot products.
- **Rust vs. OpenBLAS Split**: Prefer `faer` for pure-Rust `id`/`roc-arcade` Wasm/Android binaries, and use OpenBLAS `0.3.32+` (`DYNAMIC_ARCH` + `WASM128_GENERIC` where needed) for Python/ML/LAPACK workloads.

## 6. Verification & Epistemic Notes

- **Verified Facts**: All `WASM128_GENERIC`, GCC 15 ARM64 `DDOT` workaround, Neoverse V1/N2/V3, `STRMM`/`SSYMM` non-SME, `CDOT`/`ZDOT` ABI, concurrent `SYRK`, and Reference-LAPACK items are verified from `OpenMathLib/OpenBLAS` GitHub Releases, Issue `#5735`, and EasyBuild Oct 30, 2026 release notes.
