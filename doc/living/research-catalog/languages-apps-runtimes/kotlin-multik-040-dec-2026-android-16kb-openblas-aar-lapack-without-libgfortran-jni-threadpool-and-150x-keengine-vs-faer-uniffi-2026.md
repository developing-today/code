# Kotlin `multik 0.4.0` (Dec 2026): Android 16 KB-Aligned OpenBLAS AARs, `libgfortran`-Free LAPACK, Per-ClassLoader JNI Thread-Pool Isolation & 150x `KEEngine` vs. Rust `faer`/UniFFI

> **Status**: Living Research Reference (`Lane 3 — Languages, Apps & Runtimes`)
> **Verified**: 2026-12-28
> **Primary Targets**: `id` (Android & KMP), `fleet`, `launchpad`, Android 16 KB ELF/JNI packaging, OpenBLAS & pure-Rust linear algebra trade-offs
> **Related Catalog Entries**:
>
> - [Android 16 KB Page Size Enforcement (2025–2027): NDK r28, ELF `PT_LOAD`/`RELRO` Alignment & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
> - [Android NDK r28 to r29 & `cargo-ndk 4.12` (2025–2026): Feb 2027 16 KB Enforcement, Allocator/ZRAM Rules & Rust `jniLibs`](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
> - [`jni-rs 0.22.0` to `0.22.5` (2026): `AttachGuard`, Pending-Exception UB, `bind_java_type!`, Android MUTF-8 & vs. UniFFI/Diplomat](./jni-rs-0220-to-0225-2026-attachguard-pending-exception-ub-bind-java-type-android-mutf8-and-vs-uniffi-diplomat-for-id-android-2026.md)
> - [`faer 0.24.4` vs. OpenBLAS `0.3.33` (2025–2026): Pure-Rust SIMD Linear Algebra Microkernels & Hermetic Nix/Wasm Builds](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
> - [`colmat 0.36` & `threadteam-rs` (Dec 2026): Caller-Owned Thread Teams, LAPACK 3.12 Validation & OpenBLAS/MKL Trade-Offs vs. Upstream `faer`](./colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md)
> - [OpenBLAS `0.3.34` to `0.3.35` (2026): Zen 5, Apple M `SSYRK` & LLVM AVX-512 Refresh](./openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh.md)
> - [Compose Multiplatform `1.10` to `1.13` & Kotlin `2.2.20` to `2.5.0` Stable: Wasm, Nav3, Hot Reload & Android (2026)](./compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)

## Executive Summary

JetBrains's Apache-2.0 multidimensional array and linear-algebra library [`Kotlin/multik`](https://github.com/kotlin/multik) shipped **`0.4.0`** on **December 16, 2026** (signed commit `886c127`, [Releases · Kotlin/multik](https://github.com/Kotlin/multik/releases)), marking its largest Android, JNI/OpenBLAS, and Kotlin Multiplatform (KMP) runtime overhaul since `0.2.0`. While `multik` remains labeled an incubator/alpha JetBrains project, `0.4.0` resolves four long-standing native-ABI and Android packaging failure modes that directly mirror the JNI and native-`.so` hazards we track for `id` Android and our Rust/OpenBLAS stacks:

1. **Android 16 KB-Aligned Multi-ABI AARs Without Desktop `.so` Contamination**: Every `multik` module is now published as an Android AAR (`minSdk 28`), shipping native OpenBLAS engines for **`arm64-v8a`**, **`armeabi-v7a`**, and **`x86_64`** (32-bit `x86` is explicitly unsupported), eliminating the `0.3.x` packaging bugs where Android builds pulled in `libmultik_jni-linuxX64.so`, depended on an unshipped `libc++_shared.so`, and failed 16 KB ELF page alignment (`#360`, `#415`, [Releases · Kotlin/multik](https://github.com/Kotlin/multik/releases)).
2. **LAPACK (`eig`, `eigVals`, `svd`) Without `libgfortran` or `libquadmath`**: `NativeEngine` now executes `eig`, `eigVals`, and `svd` via LAPACK on JVM, Android, and desktop Native without runtime `libgfortran` or `libquadmath` shared-library dependencies (`#401`, [Releases · Kotlin/multik](https://github.com/Kotlin/multik/releases)).
3. **Per-ClassLoader JNI Loading & Runtime OpenBLAS Thread Control**: `0.4.0` exposes `NativeEngine.setNumThreads(n)` and `NativeEngine.getNumThreads()`, fixes a JVM resource leak where every `JvmNativeEngine` instance loaded its own copy of the shared library and spawned a separate OpenBLAS thread pool, deletes extracted temp libraries, and resolves small-stack thread crashes in `inv`, `solve`, and `plu` where the prior workaround could pin the entire process single-threaded (`#399`, `#416`, [Releases · Kotlin/multik](https://github.com/Kotlin/multik/releases)).
4. **Primitive-Array `KEEngine` Rewrite (Up to 150x Faster — Upstream Claim)**: The pure-Kotlin fallback engine (`KEEngine`, used on JS, WasmJS, iOS, Intel Macs, and Android host-JVM unit tests) rewrote linear algebra directly over primitive arrays, reporting up to **150x** speedups while unifying pivoting/decomposition semantics with LAPACK (`#427`, [Releases · Kotlin/multik](https://github.com/Kotlin/multik/releases)).

### Claim Classification

| Category | Examples Grounded in This Report |
| :------- | :------------------------------- |
| **Verified Primary Facts** | Release date (Dec 16, 2026), commit `886c127`, Apache-2.0 license, Kotlin 2.3+ (JVM/Android) and Kotlin 2.5+ (JS/WasmJS/Native) requirements, Android AAR `minSdk 28` and `arm64-v8a`/`armeabi-v7a`/`x86_64` ABI matrix, `glibc >= 2.31` floor on Linux, OpenBLAS `0.3.31` bump (landed in `0.3.0`), `NativeEngine.setNumThreads`/`getNumThreads`, per-classloader load fix, and `multik-openblas` desktop-native experimental status ([Kotlin/multik README](https://github.com/kotlin/multik); [Releases · Kotlin/multik](https://github.com/Kotlin/multik/releases)). |
| **Upstream / Vendor Performance Claims** | "Faster `KEEngine` linear algebra: rewritten over primitive arrays, up to 150 times faster" ([Releases · Kotlin/multik](https://github.com/Kotlin/multik/releases)). No matrix-size breakdown, JVM/ART/WasmJS hardware table, or `KEEngine`-vs-`NativeEngine` crossover curve is published in the release notes; treat `150x` as an upper-bound microbenchmark against the old boxed-generic `0.3.x` `KEEngine`. |
| **Architectural Hypotheses for `developing-today/code`** | Keeping heavy linear algebra in Rust (`faer`/`colmat`) behind UniFFI for `id` core while adopting `multik 0.4.0`'s JNI/AAR hygiene lessons (per-classloader single-load guard, binder-thread `ClassLoader` fallback, zero `libc++_shared.so` dependency, and 16 KB ELF alignment checks) avoids shipping duplicate OpenBLAS thread pools inside `id` Android. |

## 1. Architecture & Multiplatform Engine Split

`Kotlin/multik` separates array representation (`multik-core`) from numerical execution engines (`multik-kotlin`, `multik-openblas`, `multik-default`) ([Kotlin/multik README](https://github.com/kotlin/multik)):

| Module | Implementation | Supported Targets in `0.4.0` | Notes & Caveats |
| :----- | :------------- | :--------------------------- | :-------------- |
| `multik-core` | Core `NDArray<T, D>` types, `mk` factory DSL, strided views, Math/LinAlg/Statistics interfaces | JVM, Android, JS, WasmJS, `linuxX64`, `mingwX64`, `macosArm64`, `iosArm64`, `iosX64`, `iosSimulatorArm64` | Pure Kotlin; `macosX64` was dropped in `0.3.1` (`#322`). |
| `multik-kotlin` (`KEEngine`) | Pure-Kotlin math, statistics, and primitive-array linear algebra | All targets above | Still lacks `eig` and `svd` (`UnsupportedOperationException`, `#401`). |
| `multik-openblas` (`NativeEngine`) | C++/JNI (JVM/Android) and Kotlin/Native `cinterop` (indirect `ccall` since `0.3.1`, `#320`) wrapping OpenBLAS `0.3.31` + LAPACK | JVM, Android (`arm64-v8a`, `armeabi-v7a`, `x86_64`), `linuxX64`, `mingwX64`, `macosArm64` | Requires Linux `glibc >= 2.31`. Desktop native (`linuxX64`, `mingwX64`, `macosArm64`) is explicitly documented as **experimental and unstable** ([Kotlin/multik README](https://github.com/kotlin/multik)). |
| `multik-default` | Composite dispatcher combining `NativeEngine` with automatic fallback to `KEEngine` | All targets above | In `0.4.0`, falls back to `KEEngine` when the native library cannot load (e.g., Intel Macs or Android host-JVM unit tests) instead of throwing (`#360`). |

### Version & ABI Evolution (`0.2.3` -> `0.4.0`)

- **`0.3.0` (Mar 5, 2026)**: Raised minimum JVM bytecode target from 8 to 11 (`#290`), upgraded OpenBLAS from `0.3.26` to **`0.3.31`** (`#275`), added `binary-compatibility-validator` for public API surface tracking (`#277`), and reworked CMake native packaging (`#297`, `#298`).
- **`0.3.1` (Apr 21, 2026)**: Dropped deprecated `macosX64` (`#322`), fixed `multik-default` iOS publication (`#318`), and switched `multik-openblas` Kotlin/Native `cinterop` to indirect `ccall` mode (`#320`).
- **`0.4.0` (Dec 16, 2026)**: Raised language/klib baseline to Kotlin 2.3+ (JVM/Android) and Kotlin 2.5+ (JS/WasmJS/Native, `#376`, `#417`), shipped Android AARs (`minSdk 28`), removed `libgfortran`/`libquadmath` runtime dependencies for LAPACK, fixed OpenBLAS thread-pool duplication and Android JNI discovery, and rewrote `KEEngine` linear algebra over primitive arrays.

## 2. Android 16 KB Alignment, AAR Packaging & JNI ABI Hardening

`multik 0.4.0`'s release notes read like a field guide to real-world Android JNI packaging bugs—every one of which directly affects Rust/C++/Zig `.so` packaging in `id` Android ahead of Google Play's 16 KB page-size enforcement:

1. **Desktop `.so` Contamination & Missing `libc++_shared.so` (`#360`, fixes `#214`)**: Prior to `0.4.0`, Android consumers depending on `multik-default` or `multik-openblas` could pull `-jvm` JAR artifacts containing desktop libraries, failing Gradle/AGP ABI packaging with `"libmultik_jni-linuxX64.so is not an ABI"`. Even on Android `arm64-v8a`, the shared library dynamically linked against `libc++_shared.so` (which the library did not ship) and was **not 16 KB page-aligned**. Publishing every module as an Android AAR (`minSdk 28`) with proper `jniLibs` ABI directories (`arm64-v8a`, `armeabi-v7a`, `x86_64`) and 16 KB ELF alignment resolved all three simultaneously.
2. **Thread Context ClassLoader Failures on Binder & ForkJoinPool Threads (`#380`, fixes `#203`)**: Engine discovery previously failed with `"Fail to find engine"` in Android apps using `android:sharedUserId` or `android:process`, whenever the first `multik` call occurred on an Android **Binder thread**, or on the JVM when the first call occurred inside `ForkJoinPool.commonPool()` in a fat JAR. This is a classic `ServiceLoader` / `Thread.currentThread().contextClassLoader` trap: Binder and ForkJoin worker threads often carry a bootstrap or system classloader that cannot see app-packaged engine providers unless the library falls back to its own defining classloader.
3. **Host-JVM Unit Test Fallback (`#360`)**: On Android projects running local Robolectric/JUnit tests on a developer laptop or CI host JVM, `multik-default` previously threw an error when Android native `.so` binaries could not load. `0.4.0` cleanly falls back to `KEEngine` (though note `eig`/`svd` will still throw `UnsupportedOperationException` under `KEEngine`).

## 3. OpenBLAS & LAPACK Without `libgfortran`, Thread Pools & Small-Stack Crashes

Shipping BLAS/LAPACK across heterogeneous JVMs and Android devices exposes three sharp runtime hazards that `0.4.0` addressed directly:

- **Eliminating `libgfortran` & `libquadmath` (`#401`, fixes `#127`)**: Traditional Fortran-compiled LAPACK builds drag in dynamic `libgfortran.so` and `libquadmath.so`, which break portability across Linux distros, fail on Android (where the NDK ships Clang/LLVM without GNU Fortran runtime libraries), and complicate Nix/hermetic packaging. In `0.4.0`, `NativeEngine` computes `eig`, `eigVals`, and `svd` via LAPACK on JVM, Android, and desktop Native with zero `libgfortran`/`libquadmath` runtime dependencies.
- **Per-ClassLoader Single-Load & Runtime Thread Control (`#416`, fixes `#75`)**: Previously on the JVM, each `JvmNativeEngine` instantiation extracted and loaded its own copy of the native library—meaning multiple instances silently spawned **independent OpenBLAS thread pools**, causing severe CPU oversubscription and temporary-file leaks. `0.4.0` loads the native library once per `ClassLoader`, deletes the extracted temporary file, and exposes `NativeEngine.setNumThreads(n)` and `NativeEngine.getNumThreads()`.
- **Small-Stack Thread Crashes in `inv`, `solve`, and `plu` (`#399`, fixes `#76`)**: Native LAPACK calls previously crashed with stack overflows on threads configured with small stacks (common on Android worker pools, Netty/Ktor event loops, or coroutine dispatchers). Worse, the previous workaround could leave the **entire process single-threaded** by globally clamping OpenBLAS thread count. `0.4.0` fixes the stack-allocation failure without globally degrading process concurrency.
- **OpenBLAS `0.3.31` Lag vs. Upstream `0.3.33–0.3.35`**: Note that `multik 0.4.0` remains on OpenBLAS `0.3.31` (updated in `0.3.0`, `#275`), whereas upstream [OpenMathLib/OpenBLAS](https://github.com/OpenMathLib/OpenBLAS/releases) reached `0.3.33` in April 2026 (adding `WASM128_GENERIC`, Apple M SME `SGEMM` criteria fixes, parallel `SYRK` serialization fixes, and Neoverse V2/V3 + Cortex A725/X925 autodetection) and `0.3.34–0.3.35` later in 2026 (Zen 5 and LLVM AVX-512 fixes). Teams needing Zen 5 or Apple Silicon SME tuning will see a gap relative to newer OpenBLAS or pure-Rust `faer`/`colmat`.

## 4. Performance Engineering: 150x `KEEngine`, Zero-Copy Views & Strided Complex BLAS Fixes

`0.4.0` also illustrates how subtle ABI and memory-layout bugs silently corrupt numerical results or destroy throughput:

- **Strided & Complex BLAS ABI Bugs (`#373`, `#374`, `#381`)**: Prior to `0.4.0`, native `dot` returned all zeros for non-contiguous views (such as `a[0]` of a 3D array or a transposed matrix times a vector), complex views with non-zero offsets read wrong elements, and native complex `dot` returned garbage imaginary parts because `alpha` and `beta` scalars were passed to BLAS as real numbers rather than complex pairs. Native `norm` and `normF` also returned wrong values on views (`#381`).
- **Single-Call Native Matrix `pow` (`#410`)**: Computing matrix powers now executes in a single native boundary crossing rather than repeated JNI round-trips, and integer-matrix `pow` no longer throws `UnsupportedOperationException` in `multik-default`.
- **Zero-Copy View Semantics (`#349`)**: `reshape`, `squeeze`, `unsqueeze`, and `expandDims` now return views whenever the target shape fits existing strides (previously copied for any non-contiguous array), eliminating allocations at the cost of a breaking aliasing change (writes to the returned view now mutate the source array).
- **`KEEngine` Primitive-Array Rewrite (`#427`)**: Rewriting `KEEngine` linear algebra over primitive arrays (`DoubleArray`/`FloatArray`) rather than generic boxed `NDArray` accessors eliminates per-element boxing and virtual dispatch, driving the upstream-reported **up to 150x** speedup while aligning complex `pluC` pivoting (`|re| + |im|`) and reduced `qr` shapes (`Q` is `m × k`, `R` is `k × n` where `k = min(m, n)`) with LAPACK.

## 5. Comparative Trade-Off Matrix

| Dimension | `Kotlin/multik 0.4.0` (`multik-default`) | Rust `faer 0.24.4` / `colmat 0.36` via UniFFI or `jni-rs` | Standalone OpenBLAS (`0.3.34–0.3.35`) via C FFI |
| :-------- | :--------------------------------------- | :-------------------------------------------------------- | :----------------------------------------------- |
| **Android 16 KB Packaging** | Built-in AAR (`minSdk 28`, `arm64-v8a`, `armeabi-v7a`, `x86_64`, no `libc++_shared.so`) | Full control via `cargo-ndk` + `-Clink-arg=-z,max-page-size=16384`; zero C++ runtime | Requires custom NDK CMake cross-build + alignment audit |
| **Thread-Pool Isolation** | Process-global OpenBLAS pool (1 per `ClassLoader`), mutable via `NativeEngine.setNumThreads(n)` | `colmat`: caller-owned `threadteam-rs` token (zero global state); `faer`: scoped Rayon `Par` | Process-global pool (`OPENBLAS_NUM_THREADS`), prone to nested oversubscription |
| **Wasm / JS Support** | Pure-Kotlin `KEEngine` on WasmJS/JS (no `eig`/`svd`; needs Kotlin 2.5+) | `faer` compiles cleanly to `wasm32` (`no_std` capable) with full decompositions | `WASM128_GENERIC` experimental in `0.3.33+`; heavy C/Fortran build graph |
| **Hermetic Nix & Desktop Native** | Linux requires `glibc >= 2.31`; desktop Native (`linuxX64`/`macosArm64`/`mingwX64`) marked experimental/unstable | First-class hermetic Nix/Cargo builds; native SIMD (`pulp`/AVX-512/NEON) with zero Fortran | Mature on Linux/macOS, but `DYNAMIC_ARCH` + compiler flags complicate Nix reproducibility |
| **LAPACK Completeness** | `eig`, `eigVals`, `svd`, `lu`/`plu`, `qr`, `inv`, `solve` on `NativeEngine` (`KEEngine` lacks `eig`/`svd`) | Full LU/QR/Cholesky/SVD/eigendecomposition in pure Rust (`colmat` nightly-validated vs. LAPACK 3.12) | Full Reference-LAPACK coverage |
| **Maturity / API Stability** | Alpha incubator; `binary-compatibility-validator` active; major breaking changes in `0.4.0` | Actively evolving pre-1.0 Rust APIs, but compiled statically into app binary | Decades-old stable CBLAS/LAPACKE ABI |

## 6. Cross-Platform, Kotlin 2.5 / WasmJS & Nix Implications

- **Kotlin Compiler Coupling**: Because `multik 0.4.0` klibs are compiled with **Kotlin 2.5**, any KMP project targeting JS, WasmJS, or Kotlin/Native **must** upgrade to Kotlin 2.5+ (JVM and Android consumers can remain on Kotlin 2.3+, [Kotlin/multik README](https://github.com/kotlin/multik)).
- **WasmJS & iOS Engine Gap**: Neither WasmJS nor iOS (`iosArm64`, `iosX64`, `iosSimulatorArm64`) ships `multik-openblas`; both run solely on `KEEngine`. Any shared KMP business logic calling `eig` or `svd` will throw `UnsupportedOperationException` on iOS and WasmJS.
- **Nix & Linux `glibc` Constraint**: `multik-openblas` requires `glibc >= 2.31` on Linux and relies on `gcc`, `g++`, and `gfortran` (>= 8, matching major versions) for full from-source builds (`./gradlew assemble`). In our Nix-first CI (`developing-today/code`), building `multik-openblas` from source adds a multi-compiler toolchain burden compared to pure-Rust `faer`/`colmat`.

## 7. Failure Modes & Migration Footguns (`0.3.x` -> `0.4.0`)

1. **Silent Source Mutation via Views (`#349`)**: Code that mutated the result of `reshape`, `squeeze`, `unsqueeze`, or `expandDims` assuming a copy (previously true for non-contiguous arrays) will now mutate the underlying source array in place.
2. **Near-Singular Matrix Inversion (`#406`)**: `KEEngine`'s `inv` and `solve` previously threw `ArithmeticException` for any pivot below `1e-7` (`1e-6` for `Float`). In `0.4.0`, they match LAPACK and throw only on an **exactly zero** pivot—meaning ill-conditioned matrices now return inaccurate floating-point values instead of failing fast.
3. **Exception Type Unification (`#349`)**: Numerical failures now consistently throw `ArithmeticException`, missing dtype/platform support throws `UnsupportedOperationException`, invalid inputs (`NaN`, mismatched shapes) throw `IllegalArgumentException`, and missing native libs on `JvmNativeEngine` throw `EngineMultikException` instead of `UnsatisfiedLinkError`.
4. **Empty-Collection & `asType` Breaks**: `asType` is deprecated in favor of `toType<O>()` because `0.3.x` `asType` bit-cast elements instead of converting them (`1` became `4.9E-324` on Native). Code compiled against `0.3.x` calling `mk.ndarray(emptyCollection)` on JVM now sees `IllegalArgumentException` until recompiled (recompiled code gets an empty array).
5. **Android Dependency Coordinate Migration (`#360`)**: Android builds must switch from `-jvm` artifacts to root coordinates (`org.jetbrains.kotlinx:multik-default:0.4.0` or `multik-openblas:0.4.0`) and meet `minSdk 28`.

## 8. Concrete Relevance & Actionable Ideas for `developing-today/code`

- **Recommendation for `id` Android (`pkgs/id` + Kotlin UI)**: **Do not** adopt `multik-openblas` as a second native linear-algebra runtime alongside our Rust `id` core—bundling OpenBLAS inside an Android APK alongside Rust/UniFFI adds binary size and introduces a second global worker thread pool competing with Tokio/Rayon on mobile cores. Keep heavy math in Rust (`faer` or `colmat` with caller-owned `threadteam-rs`) across Android, desktop, and Wasm.
- **When `multik 0.4.0` *Is* Worth Using**: For pure-Kotlin/JVM prototyping, Android UI-side small-matrix geometry/signal helpers where crossing JNI to Rust is unnecessary (`multik-kotlin` / `KEEngine` only, avoiding OpenBLAS native bloat), or Kotlin notebooks/tooling.
- **Four Transferable JNI/Android Hardening Checks for `id` Android**:
  1. **Binder-Thread & Multi-Process ClassLoader Test**: Verify our UniFFI/`jni-rs` Android loader explicitly resolves classes/libraries using the defining `ClassLoader` (not only `Thread.currentThread().contextClassLoader`) under Binder threads and multi-process manifests—directly preventing the class of bug `multik` hit in `#380`.
  2. **Per-ClassLoader Once-Only Native Init**: Ensure any Rust-side global runtime or thread pool initialized via `JNI_OnLoad` / JNA / UniFFI is strictly singleton-guarded per process/classloader and cleans up extracted temp `.so` artifacts on JVM host tests (`#416`).
  3. **Small-Stack Thread Fuzz/Unit Test**: Test Rust FFI entry points invoked from constrained-stack Android worker threads (e.g., 256–512 KB stack) so recursive or stack-allocated buffers cannot trigger `SIGSEGV` (`#399`).
  4. **AAR/APK 16 KB + `NEEDED` Gate**: Keep CI checks verifying `p_align >= 16384` and zero unbundled `libc++_shared.so` / `libgfortran.so` / desktop `.so` leaks in Android artifacts (`#360`).

## 9. Primary Sources & Further Reading

- [Releases · `Kotlin/multik` (`0.4.0`, Dec 16, 2026; `0.3.1`, Apr 21, 2026; `0.3.0`, Mar 5, 2026)](https://github.com/Kotlin/multik/releases)
- [`Kotlin/multik` Repository & Platform Matrix (Apache-2.0)](https://github.com/kotlin/multik)
- [Releases · `OpenMathLib/OpenBLAS` (`0.3.31`–`0.3.33`, 2026)](https://github.com/OpenMathLib/OpenBLAS/releases)
- [OpenBLAS `0.3.33` Milestone (`#52`)](https://github.com/OpenMathLib/OpenBLAS/milestone/52?closed=1)
