---
slug: julia-112-to-113-juliac-trimmable-binaries-privatize-c-abi-and-libblastrampoline-openblas-2026
title: "Julia 1.12–1.13 JuliaC Trimmable Native Binaries, --privatize C-ABI Isolation & libblastrampoline OpenBLAS Multiplexing (2026)"
lane: research-library-lane3
category: languages-apps-runtimes
status: completed
last_researched_at: 2026-12-27T22:48:00Z
next_refresh_at: 2027-03-27T22:48:00Z
related_issues:
  - "#20785"
related_items:
  - abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026
  - openblas-dynamic-arch-woes-fil-c-l3-race-fixes-and-eigen-dec-2026-zen5-blas-lapack-benchmarks-2026
  - colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026
  - faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026
  - cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026
  - crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026
tags:
  - julia
  - juliac
  - c-abi
  - dynamic-linking
  - openblas
  - libblastrampoline
  - ilp64
  - nix
  - performance-engineering
---

# Julia 1.12–1.13 `JuliaC.jl` Trimmable Native Binaries, `--privatize` C-ABI Isolation & `libblastrampoline` OpenBLAS Multiplexing (2026)

## Executive Summary

Between Julia `1.12` (late 2025) and Julia `1.13.0`–`1.13.2` (September–October 2026; `1.12` officially unmaintained as of September 10, 2026), Julia's ahead-of-time (AOT) binary compilation story transitioned from an in-repo experimental script (`share/julia/juliac/juliac.jl`) to a standalone package and CLI app, **[`JuliaC.jl`](https://github.com/JuliaLang/Juliac.jl)** (`juliac`). Paired with `--trim=safe`, `--compile-ccallable`, and Unix `--privatize[=<salt>]` symbol-versioning isolation, Julia can now emit multi-megabyte native executables and C-ABI shared libraries that omit `libllvm` and `libjulia-codegen`—demonstrated in production in December 2026 by [`Strata.jl` 1.0](https://discourse.julialang.org/t/ann-strata-jl-1-0-a-full-gui-library-in-pure-julia-that-compiles-to-3-4-mib-native-binaries/143822) (~3–4 MiB trimmed native GUI binaries).

Simultaneously, Julia's **[`libblastrampoline`](https://github.com/JuliaLinearAlgebra/libblastrampoline)** (packaged up to `5.15.0` in late 2026 Spack distributions) remains the cleanest battle-tested pattern in the industry for solving **BLAS/LAPACK dynamic-linking ABI collisions**—specifically demuxing `ILP64` (`64_` symbol-suffixed OpenBLAS) vs. `LP64` backends at runtime via Procedure Linkage Table (PLT) trampolines. For `developing-today/code`, Julia is **not** a replacement for Rust, Zig, or Roc on Android, Cloudflare Workers/Wasm, or hermetic Nix builds, but `JuliaC.jl`'s `--privatize` symbol-salting and `libblastrampoline`'s PLT-demuxing architecture offer directly reusable blueprints for `id`, `Roc`, `Launchpad`, `Super`, and `Fleet` DLL/plugin boundaries.

## Architecture & Evolution (2024–2026)

### From `PackageCompiler.jl` to `JuliaC.jl` (`compile → link → bundle`)

Historically, shipping standalone Julia executables or shared libraries relied on `PackageCompiler.jl`, which bundled the full Julia runtime **plus** LLVM codegen and unpruned standard libraries—producing 200 MiB–1+ GiB bundles because the compiler had to remain available for any uninferred dynamic dispatch.

- **Julia `1.12` (2025)**: Introduced `@main(args::Vector{String})`, experimental `--trim=safe`, and the in-tree `juliac.jl` script. Early 1.12 builds suffered from severe practical restrictions (such as dynamic `ccall` library name limitations in `JuliaLang/julia#57707` and fragile rpath handling).
- **Julia `1.13.0`–`1.13.2` (Sept–Oct 2026)**: Graduated `juliac` into the standalone **[`JuliaC.jl`](https://github.com/JuliaLang/Juliac.jl)** package/app (`pkg> app add JuliaC`), expanded `--trim` coverage to `finalizers`, `@cfunction`, and `mapreduce`, fixed multiple trimming verifier bugs, and switched `--cpu-target` default behavior from the running host CPU to the system image targets (or `JULIA_CPU_TARGET`).
- **Explicit 3-Stage Pipeline**: `JuliaC.jl` exposes both a CLI (`juliac`) and a composable Julia API:
  1. `ImageRecipe` (**compile**): Compiles the entry package/file to an object/bitcode/sysimage artifact (`--output-exe`, `--output-lib`, `--output-sysimage`, `--output-o`, `--output-bc`), optionally running `--trim=safe` and `--compile-ccallable`.
  2. `LinkRecipe` (**link**): Invokes the system C compiler (`clang`/`gcc` on Unix, MSYS2 MinGW on Windows) with configurable `rpath` (`"@bundle"` for relocatable distribution vs. `"@julia"` for local dev).
  3. `BundleRecipe` (**bundle**): Assembles `<output_dir>/bin`, `<output_dir>/lib`, and `<output_dir>/lib/julia` (Windows: flat `<output_dir>/bin`), copies required stdlibs/artifacts (`--bundle-lazy-artifacts` optional), sets relative rpaths (`@loader_path/../lib` on macOS, `$ORIGIN/../lib` on Linux), and creates convenience versioned `.dylib` symlinks on macOS.

### `--privatize[=<salt>]`: Isolating Multiple Runtimes in One Process

A recurring failure mode in C-ABI plugin hosts (Python extensions, Rust/Zig host binaries, game engines) is loading two shared libraries that each depend on different builds or versions of the same runtime (`libjulia`, `libstdc++`, or `libopenblas`), causing the dynamic linker's global symbol namespace to silently bind calls to the wrong runtime.

`JuliaC.jl`'s `--privatize[=<salt>]` flag on Unix addresses this directly at bundle time:

- Prefixes bundled `libjulia` filenames and ELF/Mach-O symbol versions with a deterministic salt (derived from product + Julia versions by default, or an explicit salt matching `[A-Za-z_][A-Za-z0-9_]*` up to 8 characters).
- Prevents symbol interposition when a host process embeds multiple Julia-compiled shared libraries or loads a Julia `.so`/`.dylib` alongside another runtime.

### `libblastrampoline` & OpenBLAS `ILP64` vs. `LP64` ABI Multiplexing

BLAS and LAPACK are a living ABI surface (e.g., LAPACK `3.12.0` added `dgedmd_`, implemented in OpenBLAS `0.3.24`). Two orthogonal ABI axes routinely break dynamic linking in multi-language processes:

1. **Integer Width (`LP64` vs. `ILP64`)**: 32-bit vs. 64-bit integer arguments for matrix dimensions and indices. Linking an unsuffixed `ILP64` `libopenblas.so` into a process that also loads a system `LP64` BLAS clobbers identically named symbols (`dgemm_`, `cblas_dgemm`), causing silent corruption or segfaults (documented since `JuliaLang/julia#4923` and revisited in [Quansight Labs' 2025 BLAS/LAPACK packaging analysis](https://labs.quansight.org/blog/blas-lapack-packaging)).
2. **Threading Runtime Conflicts**: Serial (`openblas`), pthreads (`openblasp`), and OpenMP (`openblaso` / `libgomp` / `libomp`) builds clash when mixed in one address space (similar to NVIDIA's two-layer [NVPL BLAS](https://docs.nvidia.com/nvpl/25.1.1/blas/programming_model/building_and_linking.html) interface/core split).

**How `libblastrampoline` solves it**:

- **PLT Trampoline Demuxer**: Binaries link against `libblastrampoline.so` instead of a concrete BLAS library. Every BLAS/LAPACK entrypoint routes through a lightweight PLT trampoline to a runtime-configurable function pointer table.
- **`64_` Symbol Suffixing**: Julia builds OpenBLAS with `ILP64` symbols suffixed by `64_` (e.g., `dgemm_64_`), allowing both `LP64` and `ILP64` interfaces to coexist safely in the same process without symbol collision.
- **Runtime Switching & Layering**: On load, `libblastrampoline` inspects `LBT_DEFAULT_LIBS` (semicolon-separated list, falling back to compile-time `LBT_FALLBACK_LIBS`). At runtime, callers can invoke `lbt_forward(libname, clear, verbose)`—with `clear=1` to reset mappings or `clear=0` to layer split BLAS + LAPACK libraries (e.g., `lbt_forward("libblas.so", 1, 0); lbt_forward("liblapack.so", 0, 0);`).
- **Verified Backends**: OpenBLAS (default in Julia), Reference BLAS/LAPACK, Intel oneMKL (`MKL.jl`), Apple Accelerate (`AppleAccelerate.jl`), BLIS (`BLISBLAS.jl`), AMD AOCL (`AOCL.jl`), ARMPL, NVPL BLAS, and Fujitsu BLAS.

## Design Trade-offs, Failure Modes & Operational Gotchas

1. **The `__init__()` Trimming Root Hazard (`StrictMode.jl#28`, Sept 2026)**:
   - Under `juliac --trim=safe --compile-ccallable`, the trimmer retains every loaded package's `__init__()` as a compilation root.
   - In September 2026, `PureBLAS.jl`'s CI discovered that upgrading a transitive dependency (`StrictMode.jl` `0.3.10` → `0.4.1`) broke `--trim=safe` builds even without calling any macro, because `__init__()` wrote a banner to `stderr` (`::IO`, an abstract global), triggering dynamic dispatch (`Verifier error #1: trim verification not yet implemented for builtin Core.invoke_in_world`).
   - **Mitigation pattern** (verified in `StrictMode.jl` `0.4.2`): Avoid abstract `IO` globals in `__init__()`; use a concrete `foreigncall` (`ccall(:jl_safe_printf, Cvoid, (Cstring,), msg)`) or gate `__init__()` behind a compile-time `const` preference that dead-code-eliminates to `nothing`.
2. **Type-Stability & Closed-World Enforcement**:
   - `--trim=safe` does **not** forbid heap allocation or GC (`libjulia` still ships); the actual blocker is **type instability / dynamic dispatch**. Any reachable untyped call forces the verifier to fail rather than silently bundling LLVM.
   - For applications needing dynamic scientific packages (`DataFrames`, `DifferentialEquations`, ML, HTTP), [`Strata.jl` 1.0](https://discourse.julialang.org/t/ann-strata-jl-1-0-a-full-gui-library-in-pure-julia-that-compiles-to-3-4-mib-native-binaries/143822) demonstrates the pragmatic split-process escape hatch: compile a trimmed ~3–4 MiB frontend and communicate zero-copy over OS shared-memory slabs + lock-free ring buffers (`ShmBridge`) with a stock-Julia worker process, isolating 500 ms worker GC pauses from 60 FPS UI rendering.
3. **Foreign-Thread & Embedding Discipline**:
   - Pre-1.12 embedded shared libraries suffered segfaults when `@ccallable` entrypoints were invoked from arbitrary foreign OS threads; while Julia 1.12+ addressed foreign-thread adoption bugs, C-ABI hosts must still respect GC safepoints and avoid passing Julia-managed pointers across FFI without explicit rooting.
4. **C++ Runtime (`libstdc++`) & `musl` Friction**:
   - Bundled JLL artifacts built against newer `libstdc++` versions can collide with older host `libstdc++` when embedded inside Python or Linux distro hosts. Community reports also caution that targeting `musl` libc for portable static Julia binaries remains a dead end compared to glibc-pinned or Zig-linked Rust/C binaries.

## Benchmarks & Performance (2026 Primary Data)

| Metric / Workload                                                     | Prior Baseline                                                           | 2026 Verified Result                                                                               | Source & Caveat                                                                                                                                                                                                              |
| :-------------------------------------------------------------------- | :----------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Package Precompilation** (39 workflows, geometric mean)             | Julia `1.12`                                                             | **~30% faster** in Julia `1.13`                                                                    | [Julia 1.13 Highlights](https://julialang.org/blog/2026/09/julia-1.13-highlights/) (macOS Apple M5 Pro & Linux Ryzen 9 5950X)                                                                                                |
| **GC Marking Time** (skipping image objects)                          | `1.12`: Bare 35 ms; `Revise` 50 ms; `PythonCall` 90 ms; `GLMakie` 187 ms | `1.13`: Bare **2 ms**; `Revise` **11 ms**; `PythonCall` **30 ms**; `GLMakie` **68 ms**             | [Julia 1.13 Highlights](https://julialang.org/blog/2026/09/julia-1.13-highlights/) (official release benchmark)                                                                                                              |
| **`@spawn` Task Scheduling** (`#61826`, single-thread wake)           | Waking all idle threads                                                  | **1.1–1.6×** on 16-core Linux; **10–300×** on Windows & oversubscribed hosts                       | [Julia 1.13 Highlights](https://julialang.org/blog/2026/09/julia-1.13-highlights/) (varies by OS/oversubscription)                                                                                                           |
| **Trimmed Native GUI Binary** (`Strata.jl` 1.0, `juliac --trim=safe`) | `PackageCompiler.jl`: 200 MiB–1+ GiB                                     | **~3–4 MiB** native binary, tens-of-ms startup, **0 B/frame**, **2.246 ms (~445 FPS)** at 1280×720 | [Strata.jl 1.0 announcement](https://discourse.julialang.org/t/ann-strata-jl-1-0-a-full-gui-library-in-pure-julia-that-compiles-to-3-4-mib-native-binaries/143822) (vendor/author report; `SDL2_jll` + `FreeType2_jll` only) |
| **Default Package Compression**                                       | `gzip`                                                                   | `zstd` (Julia `1.13`)                                                                              | [Julia 1.13 Highlights](https://julialang.org/blog/2026/09/julia-1.13-highlights/)                                                                                                                                           |

## Cross-Platform, WebAssembly, Android & Nix Implications

- **WebAssembly & Mobile (Android / iOS)**: Official `libjulia` + `JuliaC.jl` does **not** provide a first-class production target for browser WebAssembly, Cloudflare Workers (`workerd`), or Android 16 KB-aligned JNI `.so` libraries. At JuliaCon 2026, [AtelierArith presented `julia-vm-oss`](https://pretalx.com/juliacon-2026/talk/TXMEAT/)—a Rust-implemented subset Julia VM compiled to iOS/iPadOS and browser Wasm—explicitly to bypass `libjulia`'s platform limitations.
- **Nix & Hermetic Packaging**:
  - `JuliaC.jl`'s `--bundle` rpath rewriting (`$ORIGIN/../lib` on Linux, `@loader_path/../lib` on macOS) interacts subtly with Nix's `autoPatchelfHook` and `fixupPhase`, which strip non-store `RUNPATH` entries unless `--bundle` outputs are either kept self-contained in `$out/lib` or explicitly patched to Nix store paths.
  - `libblastrampoline`'s `LBT_DEFAULT_LIBS` environment variable is a double-edged sword in Nix: it enables zero-rebuild BLAS backend swapping (OpenBLAS vs. Apple Accelerate vs. BLIS), but impure host `LBT_DEFAULT_LIBS` values can leak into builds unless scrubbed in derivation wrappers and pinned via `LBT_FALLBACK_LIBS`.
  - Julia `1.13`'s manifest registry tracking and recursive `[sources]` collection improve reproducibility for private Julia repos, narrowing (though not eliminating) the gap with Nix `Cargo.lock` / `flake.lock` determinism.

## Concrete Relevance to `developing-today/code`

| Repository / Program                                    | Applicability & Concrete Takeaway                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| :------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`id` & `Roc` Host/Plugin ABI**                        | Do **not** embed `libjulia` in `id` Android or Cloudflare Workers (use Rust/Zig/Roc). However, adopt `JuliaC.jl`'s **`--privatize` symbol-version salting** pattern if `id` or `Roc` hosts ever load multiple native plugins sharing a common dynamic runtime, and pair it with `abi-cafe`/`libabigail` CI gates.                                                                                                                                                                                                                                                                          |
| **Linear Algebra & OpenBLAS (`Fleet` / `Super` / Nix)** | For pure-Rust/Wasm/Nix paths, [`faer`](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md) and [`colmat`](./colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md) remain cleaner than OpenBLAS. Where C/Fortran LAPACK or vendor BLAS (`Apple Accelerate`, `BLIS`, `OpenBLAS`) must be swapped without recompiling Nix closures, **`libblastrampoline` + `64_` ILP64 suffixing** is the gold-standard ABI firewall against LP64/ILP64 symbol clobbering. |
| **`Launchpad` & `Fleet` Native Tools**                  | The `Strata.jl` **`ShmBridge` split-process pattern** (tiny AOT native UI/control shell + shared-memory ring buffer to a heavy GC/compute worker) is directly applicable to `Launchpad`/`id` desktop shells isolating heavy Rust/Roc/AI compute workers from frame-paced UI loops.                                                                                                                                                                                                                                                                                                         |
| **Nix + Cloudflare R2 Cache**                           | Julia `1.13`'s `gzip` → `zstd` shift mirrors our `crane` `use-zstd` + R2 binary cache direction; if Julia tooling is ever added to Nix CI, scrub `LBT_DEFAULT_LIBS` and pin `JULIA_CPU_TARGET` explicitly to prevent host-CPU non-reproducibility.                                                                                                                                                                                                                                                                                                                                         |

## Verified Facts vs. Vendor/Community Claims vs. Open Gaps

- **Verified Facts**: Julia `1.13.0` (Sept 10, 2026) through `1.13.2` (Oct 15, 2026) official releases; `JuliaC.jl` CLI flags (`--trim=safe`, `--privatize[=<salt>]`, `--compile-ccallable`, `--bundle`, `--cpu-target`); Julia `1.13` precompilation/GC/`@spawn` benchmarks from the official release blog; `StrictMode.jl#28` `__init__()` trimming verifier failure and `0.4.2` `jl_safe_printf` fix; `libblastrampoline` PLT trampoline mechanism (`LBT_DEFAULT_LIBS`, `lbt_forward`, `64_` ILP64 suffixing).
- **Vendor / Community Claims**: `Strata.jl` 1.0's ~3–4 MiB binary size and ~445 FPS / 0 B/frame figures are author-reported measurements on Linux/Windows (macOS tested in CI only as of Dec 2026).
- **Open Gaps (Next Refresh: Q1 2027)**:
  - Whether `JuliaC.jl` removes the `--experimental` requirement for `--trim=safe` in Julia `1.14`.
  - Independent Linux/macOS binary-size and cold-start benchmarks comparing `juliac --output-lib --privatize` against Rust `cdylib`, Zig, and Roc shared libraries.
  - Formal Nix derivation recipe for `juliac --bundle` with `autoPatchelfHook` and scrubbed `LBT_DEFAULT_LIBS`.

## Related Research in This Catalog

- [ABI Cafe & `libabigail` `abidiff` Cross-Compiler C-ABI Verification for Rust, Zig & Roc DLL Boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [OpenBLAS Dynamic-Arch Woes, Fil-C L3 Race Fixes & Eigen Dec 2026 Zen 5 BLAS/LAPACK Benchmarks](./openblas-dynamic-arch-woes-fil-c-l3-race-fixes-and-eigen-dec-2026-zen5-blas-lapack-benchmarks-2026.md)
- [`colmat` 0.3.6 & `threadteam-rs` Dec 2026 Caller-Owned Thread Teams & LAPACK 3.12 Validation vs. `faer` & OpenBLAS](./colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md)
- [`faer` 0.24.4 vs. OpenBLAS 0.3.33 Pure-Rust SIMD Linear Algebra Microkernels & Hermetic Nix/Wasm Builds](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
- [Cosmopolitan Libc 5.0–5.1 APE `tlscc` & `cosmo_dlopen` Foreign ABI](./cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026.md)
- [Crane 0.21–0.24.0 Nix Incremental Rust Builds, `use-zstd` & Hakari R2 Cache](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)

## Primary Sources & Citations

1. [Julia 1.13 Highlights (Official Blog, Sept 10, 2026)](https://julialang.org/blog/2026/09/julia-1.13-highlights/)
2. [Julia v1.13.0 Release Announcement (Julia Discourse, Sept 10, 2026)](https://discourse.julialang.org/t/julia-v1-13-0-has-been-released/139326)
3. [Julia 1.13.1 Release Announcement (Julia Discourse, Sept 26, 2026)](https://discourse.julialang.org/t/julia-1-13-1-has-been-released/139692)
4. [Julia 1.13.2 Release Announcement (Julia Discourse, Oct 15, 2026)](https://discourse.julialang.org/t/julia-1-13-2-has-been-released/140035)
5. [`JuliaLang/JuliaC.jl` Repository & CLI/API Reference](https://github.com/JuliaLang/Juliac.jl)
6. [`JuliaC` Package Listing (Dec 24, 2026)](https://juliapackages.com/p/juliac)
7. [`StrictMode.jl` Issue #28: `0.4 __init__` Banner Breaks `juliac --trim` (Sept 6, 2026)](https://github.com/el-oso/StrictMode.jl/issues/28)
8. [`Strata.jl` 1.0 Announcement: Pure-Julia GUI Compiling to ~3–4 MiB Native Binaries (Dec 13, 2026)](https://discourse.julialang.org/t/ann-strata-jl-1-0-a-full-gui-library-in-pure-julia-that-compiles-to-3-4-mib-native-binaries/143822)
9. [`JuliaLinearAlgebra/libblastrampoline` Repository](https://github.com/JuliaLinearAlgebra/libblastrampoline)
10. [Quansight Labs: BLAS/LAPACK Packaging — LP64/ILP64, Threading & Multiplexing (Oct 23, 2025)](https://labs.quansight.org/blog/blas-lapack-packaging)
11. [NVIDIA NVPL BLAS Building & Linking Guide (LP64/ILP64 & OpenMP Runtime ABI)](https://docs.nvidia.com/nvpl/25.1.1/blas/programming_model/building_and_linking.html)
12. [JuliaLang/julia Issue #4923: ABI Conflicts Due to 64-bit `libopenblas.so`](https://github.com/JuliaLang/julia/issues/4923)
13. [LWN.net: Julia 1.12 Brings Progress on Standalone Binaries and More (Nov 4, 2025)](https://lwn.net/Articles/1044280/)
14. [JuliaCon 2026: Let's Run Julia Everywhere from Mobile to Web (`julia-vm-oss` in Rust)](https://pretalx.com/juliacon-2026/talk/TXMEAT/)
