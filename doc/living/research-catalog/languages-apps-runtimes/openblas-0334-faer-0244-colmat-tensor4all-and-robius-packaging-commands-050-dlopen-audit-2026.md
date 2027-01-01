# OpenBLAS `0.3.34`, `faer 0.24.4` / `colmat-rs`, and `robius-packaging-commands 0.5.0` `dlopen` Dependency Scanning (2026)

- **Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`#20785`)
- **Batch:** `research-library-lane3-b221-v1`
- **Snapshot date:** 2027-01-01
- **Scope:** Pure-Rust linear algebra vs. C/Fortran BLAS/LAPACK ([OpenBLAS `0.3.34`](https://github.com/OpenMathLib/OpenBLAS/releases), [`faer 0.24.4`](https://www.arewelearningyet.com/scientific-computing/), [`colmat-rs` / `tensor4all`](https://tensor4all.org/tensor4all-meta/stack/)) and automated `dlopen` runtime dependency auditing for Rust Linux packages ([`robius-packaging-commands 0.5.0`](https://docs.rs/robius-packaging-commands)).

## 1. OpenBLAS `0.3.34` vs. Pure-Rust Linear Algebra (`faer 0.24.4` & `colmat-rs`)

| Stack                                                                                 | Latest Verified State                                                                 | License                      | Threading Model                                | Key Strength                                                                                             | Main Trade-Off                                                             |
| ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | ---------------------------- | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| [OpenBLAS (`OpenMathLib/OpenBLAS`)](https://github.com/OpenMathLib/OpenBLAS/releases) | **`0.3.34`** (Jul 16–17, 2026; `openblas-src 0.10.16`)                                | BSD (GotoBLAS2 1.13 lineage) | OpenMP / pthreads / internal pool              | Mature BLAS/LAPACK; prebuilt **Windows-on-Arm (`woa64`) DLL/static** + x86/x64                           | C/Fortran cross-compile friction; compiler-specific kernel miscompilations |
| **`faer` (`0.24.4`)**                                                                 | `0.24.4` (published Jun 24, 2026; commit Oct 22, 2026; 2.8M dl/90d; `faer-ext 0.8.0`) | MIT                          | Rayon global pool                              | Pure-Rust dense & sparse factorizations; on-the-fly AoS→SoA SIMD vectorization                           | Optimized for medium/large matrices (small-matrix specialization pending)  |
| [**`colmat-rs`** (`tensor4all` stack)](https://tensor4all.org/tensor4all-meta/stack/) | Active Dec 2026 (`faer` fork)                                                         | Open source                  | Caller-owned **`threadteam`** (no global pool) | Nightly **LAPACK 3.12** suite validation; zero-alloc steady state; bitwise reproducible at fixed threads | Newer fork; verify ecosystem stability vs. upstream `faer`                 |

### Notable OpenBLAS `0.3.33`–`0.3.34` Compiler & Arch Fixes (2026)

From the [OpenBLAS GitHub releases](https://github.com/OpenMathLib/OpenBLAS/releases) (`0.3.34`, Jul 16–17, 2026; `0.3.33`, Apr 23, 2026):

- **ARM64:** Worked around a **GCC 15 `DDOT` kernel miscompilation** affecting most non-SVE targets and non-unit-stride SVE paths; fixed Neoverse V1/SVE `GEMV` accuracy and `DYNAMIC_ARCH` `STRMM`/`SSYMM` on non-SME hardware; fixed `DYNAMIC_ARCH` on **Windows on Arm**; added Neoverse N2 `SHGEMM` and Cortex A75/A76 + Neoverse V3 autodetection.
- **x86_64:** Worked around **LLVM AVX-512 `GEMM` miscompilation on Windows**; fixed MinGW `LAED3` build failure and Ninja CMake builds.
- **RISC-V & POWER:** Optimized RVV `CROT`/`ZROT` (VLEN=128 non-unit stride) and fixed runtime `BFLOAT16` probing in `DYNAMIC_ARCH`; fixed POWER9/10 `SCAL` on FreeBSD and spurious `gfortran` checks with LLVM `gmake` builds.
- **Reference-LAPACK sync:** Improved `?LAED4` step-length selection, `GVD` `LWORK` rounding, and propagation of internal errors during selected eigenvalue computation.

### Relevance to Rust, Zig, Wasm, and Android

- **Why pure-Rust (`faer` / `colmat-rs`) matters:** Avoiding C/Fortran toolchain coupling eliminates `gfortran`/MinGW/MSVC ABI mismatches and makes Wasm/Android/cross-arch Nix builds drastically simpler — especially given real-world GCC 15 and LLVM AVX-512 kernel miscompilations in C/asm BLAS.
- **Bitwise reproducibility & cooperative threading:** `colmat-rs`'s caller-owned **`threadteam`** (preventing nested thread-pool oversubscription alongside OpenMP/MPI/Julia) and bitwise-reproducible fixed-thread results align tightly with deterministic builds and **ROC Arcade / `id`** simulation goals. Note `tensor4all`'s **`tcontract`** also exposes the community **TAPP C ABI** for C/C++/Fortran callers.
- **When to keep OpenBLAS:** Keep OpenBLAS (`0.3.34`) behind optional `openblas-src` / dynamic-linking gates where legacy `ndarray-linalg` (`0.18.1`) or vendor C/Fortran callers require standard CBLAS/LAPACKE DLL boundaries.

## 2. `robius-packaging-commands 0.5.0`: `dlopen` Dependency Scanning for Linux `.deb` Bundles

[`robius-packaging-commands 0.5.0`](https://docs.rs/robius-packaging-commands) (companion hook to `cargo-packager`, updated late Dec 2026) solves a classic Linux dynamic-linking failure mode for Rust GUI apps:

- **The `dpkg-shlibdeps` blind spot:** `dpkg-shlibdeps` automatically pins versioned runtime dependencies for _statically declared_ `DT_NEEDED` shared libraries, but **misses `dlopen`'d libraries** (such as Makepad's `libEGL.so.1`, TLS `ca-certificates`, or `xdg-utils`).
- **Instruction-level soname scanning:** `robius-packaging-commands` scans the compiled binary for `dlopen` targets and counts a soname **only if a machine instruction actually references it** — avoiding false-positive `.deb` dependencies from library names that merely appear inside error-message strings.
- **Explicit overrides:** Exposes repeatable `--add-deb-dep <package>` and `--optional-deb-dep-prefix <stem>` flags for app-specific exceptions.
- **Makepad `v1.0+` simplification:** Notes that `before-packaging` is no longer needed when targeting Makepad `v1.0+`; only `before-each-package` hooks remain required for per-format bundle prep.

## Related Lane 3 Research

- [Windows PE/COFF DLL Dynamic Linking, Rust `raw-dylib`, and Zig `.def` ABI Boundaries](./windows-pe-coff-dll-dynamic-linking-dllmain-loader-lock-safe-search-order-rust-raw-dylib-rfc2627-and-zig-def-abi-boundaries-for-id-fleet-and-roc-2026.md)
- [Linebender Xilem/Masonry 0.40 and Makepad 1.0–2.0 / Project Robius (2025–2026)](./linebender-xilem-masonry-040-and-makepad-10-to-20-project-robius-2025-2026-pure-rust-cross-platform-ui-architectures-for-android-wasm-and-desktop-vs-slint-dioxus-and-compose-for-id-2026.md)
- [GNU Guix Lockfile Rust Packaging vs. Nix, Crane, `devenv`, and `crate2nix`](./gnu-guix-lockfile-rust-packaging-2025-2027-cargo-inputs-from-lockfile-rust-sources-pregenerated-binary-audit-and-vs-nix-crane-devenv-crate2nix-2026.md)
- [Wild Linker and `libwild` (2025–2026) vs. `mold` and `lld`](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
- [Android `simpleperf`, `profcollectd`, and CoreSight ETM AutoFDO (2025–2026)](./android-simpleperf-profcollectd-and-coresight-etm-autofdo-2025-2026-trbe-branch-list-bolt-rustc-1100-profile-sample-use-and-samply-workflows-for-id-android-2026.md)

## Proposed Follow-Up Issues (`Refs #20785`)

- Audit any `openblas-src` pins in workspace toolchains for GCC 15 ARM64 `DDOT` and Windows LLVM AVX-512 `GEMM` miscompilations (upgrade to OpenBLAS `>= 0.3.34` or prefer `faer 0.24.4`).
- Evaluate `colmat-rs`'s `threadteam` pattern for deterministic fixed-thread numeric kernels in Rust/Zig services.
- Consider adopting `robius-packaging-commands 0.5.0`'s instruction-referenced `dlopen` soname scan in `cargo-packager` CI steps for Linux `.deb` artifacts.

## Sources

- GitHub — [`OpenMathLib/OpenBLAS` Releases](https://github.com/OpenMathLib/OpenBLAS/releases) (`0.3.34`, Jul 16–17, 2026) and [OpenBLAS homepage](http://www.openmathlib.org/OpenBLAS/)
- Are we learning yet? — [Numerical & Scientific Computing](https://www.arewelearningyet.com/scientific-computing/) (`faer 0.24.4`, `openblas-src 0.10.16`, `ndarray-linalg 0.18.1`, Dec 2026)
- tensor4all — [Rust Stack (`colmat-rs`, `tcontract`, `threadteam`)](https://tensor4all.org/tensor4all-meta/stack/) (Dec 2026)
- ResearchGate — [`faer`: A linear algebra library for the Rust programming language](https://www.researchgate.net/publication/408331165_faer_A_linear_algebra_library_for_the_Rust_programming_language) (Nov 12, 2026)
- Docs.rs — [`robius-packaging-commands 0.5.0`](https://docs.rs/robius-packaging-commands)
