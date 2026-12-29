# Java `Project Panama` FFM API (`JEP 454`, `JEP 472`) & `jextract` (`2025`–`2026`): `JDK 25` LTS Critical Downcalls, GraalVM Native Image & the Android ART JNI Gap vs. `jni-rs` and `UniFFI` for `id` and `Roc`

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b167`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-29`
- **Next Refresh**: `2027-06-29`
- **Tracking**: `Refs #20785`
- **Related**:
  - [`jni-rs` `0.22.0`–`0.22.5` (`AttachGuard`, Pending-Exception UB & Android MUTF-8)](./jni-rs-0220-to-0225-2026-attachguard-pending-exception-ub-bind-java-type-android-mutf8-and-vs-uniffi-diplomat-for-id-android-2026.md)
  - [`UniFFI` `0.32` & `Diplomat` `0.17` Rust FFI Refresh](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
  - [`Diplomat` `0.12`–`0.15` Zero-IDL Rust C-ABI FFI](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
  - [Android 17 ART, 16KB Page Size & Rust JNI ABI](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md)
  - [`rust-bindgen` `0.71`–`0.73.2` & `cbindgen` `0.28`–`0.29.3` DLL/FFI Soundness](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)
  - [`libffi` `3.8.1`–`3.8.3` Static Trampoline Hardening & Dynamic FFI ABI Boundaries](./libffi-381-to-383-nov-dec-2026-static-trampoline-hardening-aapcs64-hfa-darwin-arm64-uaf-wasm-stack-switching-and-dynamic-ffi-abi-boundaries-for-roc-rust-and-id-2026.md)

## 1. Executive Summary

By late 2026, OpenJDK's **Foreign Function & Memory (FFM) API** (`java.lang.foreign`, finalized in JDK 22 via [`JEP 454`](https://openjdk.org/jeps/454)) has become the standard C-ABI interoperability boundary across desktop and server JVMs (`JDK 25` LTS and GraalVM Native Image), while [`JEP 472`](https://openjdk.org/jeps/472) ("Prepare to Restrict the Use of JNI") aligned JNI and FFM under uniform `--enable-native-access` integrity-by-default rules:

- **Ecosystem tipping point (`2026`)**: Major native-heavy JVM libraries have flipped their defaults—for example, [`LWJGL 3` (Aug 2026)](https://github.com/LWJGL/lwjgl3/releases) made FFM-based downcalls/upcalls the default on JDK 25+ alongside GraalVM Native Image compatibility, and toolchains like [Elide (Nov 2026)](https://elide.help/docs/toolchain/jvm/javac) now embed `jextract` C-header FFM binding generation directly into `javac` builds.
- **Performance**: Microbenchmarks (`zakgof/java-native-benchmark`, cited in [Java Code Geeks, Mar 2026](https://www.javacodegeeks.com/2026/03/project-panamas-ffm-api-in-production-replacing-jni-without-writing-c-wrappers.html)) show cached FFM downcalls outperforming raw JNI by **`~12%`** on call-only paths and **`2.2x`** on Java-to-C string conversion by reusing `MemorySegment` buffers instead of JNI's per-call `GetStringUTFChars` allocations. On vector-embedding / Product Quantization workloads, C++ invoked via FFM avoids 1D/2D array copying and runs **`2–4x`** faster than the Java Vector API ([ResearchGate Study](https://www.researchgate.net/publication/391209636_Evaluating_the_performance_of_Java_Vector_API_in_Vector_Embeddings_Operations)).
- **The Critical Android Boundary**: **FFM is not available on Android ART runtimes** ([Shreyansh Lodha, Sep 2025](https://staticvar.dev/post/kn-jni-jna-ffm/)). For `id` (which targets Android via Kotlin/ART) and `Roc` (which exposes a C ABI host boundary), any JVM-hosted tooling or server bridge can adopt FFM + `jextract`, **but** Android mobile bindings must remain on **JNI (`jni-rs` or `UniFFI` Kotlin)**—and any shared Kotlin Multiplatform (KMP) wrapper around a Rust `.so`/`.dll` must keep an explicit `actual` split between JVM-desktop (`FFM`) and Android (`JNI`).

## 2. Architecture & Core Primitives (`JEP 454` & `JEP 472`)

Verified directly from [`JEP 454`](https://openjdk.org/jeps/454) and [`JEP 472`](https://openjdk.org/jeps/472):

- **Deterministic Off-Heap Lifecycle (`Arena` & `MemorySegment`)**:
  - `MemorySegment` represents a contiguous on-heap or off-heap memory region with enforced spatial (bounds) and temporal (liveness) checks.
  - `Arena` controls thread-confinement and deallocation timing:
    - `Arena.ofConfined()`: Single-threaded, deterministic `try-with-resources` `close()` with zero GC involvement—eliminating JNI use-after-free crashes by turning them into catchable Java exceptions ([Coding Steve, Jun 2026](https://stevenpg.com/posts/calling-c-functions-from-other-languages/), [Java Code Geeks, Mar 2026](https://www.javacodegeeks.com/2026/03/project-panamas-ffm-api-in-production-replacing-jni-without-writing-c-wrappers.html)).
    - `Arena.ofShared()`: Multi-threaded deterministic close with atomic liveness checks (slightly higher access overhead).
    - `Arena.ofAuto()`: Multi-threaded, GC-managed deallocation.
    - `Arena.global()`: Unbounded lifetime (appropriate for loaded library `SymbolLookup` handles).
- **Structured Layout & Zero-Copy Access (`MemoryLayout` & `VarHandle`)**:
  - `MemoryLayout` describes C structs, padding, alignment, and byte order; `VarHandle` reads/writes fields directly off-heap without copying into Java objects or touching deprecated `sun.misc.Unsafe` (`JEP 471`).
  - Unlike JNI, `Linker.nativeLinker()` natively passes and returns C structs by value across the platform ABI (SysV AMD64, AAPCS64, Win64) using `FunctionDescriptor`.
- **Downcalls, Critical Heap Access & Upcalls**:
  - `Linker.nativeLinker().downcallHandle(symbol, descriptor, options...)` compiles a JIT-optimizable `MethodHandle` directly to the C ABI without writing a single line of C wrapper code.
  - **Critical downcalls with heap access** (`Linker.Option.critical(true)`): Allows short, non-blocking C/Rust leaf functions to receive on-heap Java arrays directly as `MemorySegment` pointers without copying off-heap—used in late-2026 high-throughput libraries like [`wickra` (Oct 2026)](https://github.com/wickra-lib/wickra/blob/main/CHANGELOG.md) to pass batch arrays directly to C ABI kernels.
  - `Linker.upcallStub(...)` generates native function pointers that call back into Java `MethodHandle`s (replacing fragile JNI `Call*Method` callbacks).
- **Integrity by Default (`JEP 472`)**:
  - Restricts **both** FFM (`MemorySegment::reinterpret`, `Linker::downcallHandle`, `SymbolLookup::libraryLookup`) and JNI (`System::loadLibrary`, native method binding) uniformly.
  - Starting in JDK 24, `--illegal-native-access=warn` is default (issuing one warning per module on first native bind); a future JDK flips default to `--illegal-native-access=deny` (`IllegalCallerException`).
  - Applications opt in explicitly via `--enable-native-access=ALL-UNNAMED` (classpath) or `--enable-native-access=M1,M2` (module path).
  - JDK ships `jnativescan` (static classpath/modulepath scanner) plus JFR events `jdk.NativeLibraryLoad` and `jdk.NativeLibraryUnload` for runtime auditing ([JEP 472](https://openjdk.org/jeps/472)).

## 3. History, Tooling (`jextract`) & GraalVM Native Image (`2024`–`2026`)

| Milestone / Tool                       | Timeline  | Technical Shift                                                                                                                                                                                    | Source                                                                                                                                                     |
| :------------------------------------- | :-------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `JEP 454` (JDK 22)                     | Mar 2024  | Finalized `java.lang.foreign` FFM API after three previews (`JEP 442`)                                                                                                                             | [JEP 454](https://openjdk.org/jeps/454)                                                                                                                    |
| `JEP 472` (JDK 24)                     | 2025      | Unified JNI + FFM native-access warnings (`--illegal-native-access=warn`), `jnativescan`, and JFR library load/unload events                                                                       | [JEP 472](https://openjdk.org/jeps/472)                                                                                                                    |
| `JDK 25` LTS & GraalVM 25 Native Image | 2025–2026 | FFM downcalls/upcalls enabled by default in GraalVM JDK 25 Native Image (Linux/Windows x64) with `reachability-metadata` / framework build items (e.g., Quarkus `#53423`)                          | [Quarkus Status](https://status.quarkus.io/), [Grokipedia JNI/FFM Summary](https://grokipedia.com/page/Java_Native_Interface)                              |
| `LWJGL 3` FFM Default                  | Aug 2026  | Switched JDK 25+ default bindings to FFM downcalls/upcalls + GraalVM Native Image compatibility                                                                                                    | [LWJGL Releases](https://github.com/LWJGL/lwjgl3/releases)                                                                                                 |
| `jextract` & Integrated Toolchains     | 2025–2026 | Standalone OpenJDK `jextract` parses C headers via libclang to emit `MethodHandle`/`MemoryLayout` Java bindings; build tools like Elide (`1.6.2`, Nov 2026) embed `--jextract` directly in `javac` | [Elide Docs](https://elide.help/docs/toolchain/jvm/javac), [HDF5 Audit 2026](https://www.hdfgroup.org/wp-content/uploads/2026/09/HDF5_SHINES_2026_001.pdf) |

## 4. Benchmarks & Performance Trade-Offs

- **Call-Only Overhead (`~12%` Faster Than JNI)**: On JMH call-only microbenchmarks (`zakgof/java-native-benchmark`, [Java Code Geeks, Mar 2026](https://www.javacodegeeks.com/2026/03/project-panamas-ffm-api-in-production-replacing-jni-without-writing-c-wrappers.html)), cached FFM `MethodHandle` downcalls beat raw JNI by `~12%`, because C2 JIT intrinsifies FFM downcall stubs without JNI's `JNIEnv*` indirection and wrapper library hop.
- **String & Buffer Marshaling (`2.2x` Faster Than JNI)**: Java-to-C string marshaling shows a `2.2x` speedup over JNI because callers can reuse a pre-allocated `MemorySegment` / `SegmentAllocator` across calls rather than paying JNI's per-call `GetStringUTFChars` allocation + release overhead.
- **Vector / Numerical Kernels (`2–4x` Over Java Vector API)**: Calling C++ SIMD kernels via FFM eliminates JNI's 1D/2D array copy tax and outperformed the Java Vector API by `2–4x` on vector-embedding distance and Product Quantization benchmarks ([ResearchGate Study](https://www.researchgate.net/publication/391209636_Evaluating_the_performance_of_Java_Vector_API_in_Vector_Embeddings_Operations)).
- **Nuance (Where FFM Loses If Misused)**:
  - Failing to cache `Linker.downcallHandle(...)` in `static final` fields adds **hundreds of nanoseconds per call** (symbol lookup + descriptor validation), erasing FFM's advantage over JNI.
  - Allocating a fresh `Arena.ofConfined()` around tiny arithmetic leaf functions causes arena allocation overhead to dominate call time—batch work or reuse a `SegmentAllocator` / `Linker.Option.critical(true)` heap segment instead.

## 5. Failure Modes & ABI Boundary Traps

1. **Uncached `MethodHandle` / Non-`static final` Constants**: C2 JIT only folds FFM `MethodHandle` invocation (`invokeExact`) into a direct native call when the handle is a `static final` constant. Dynamic or non-final handles fall back to generic dispatch.
2. **Exact Type Mismatch (`WrongMethodTypeException`)**: `MethodHandle.invokeExact` requires exact static Java argument/return types matching `FunctionDescriptor` (e.g., `(int)` vs. `(long)`, explicit `(MemorySegment)` return cast). While safer than JNI's silent stack corruption, hand-written descriptors are a maintenance trap—always pair Rust `cbindgen` headers with `jextract` ([Coding Steve, Jun 2026](https://stevenpg.com/posts/calling-c-functions-from-other-languages/)).
3. **Platform-Dependent C Struct Layouts & Endianness**: `JEP 454` explicitly notes that C struct layouts (alignment, `long` size on Win64 LLP64 vs. Linux LP64) are platform-dependent. In AOT GraalVM Native Image builds, baking host struct layouts at compile time requires target-matched `jextract` generation rather than cross-OS sharing.
4. **Restricted `MemorySegment::reinterpret` Soundness**: Any C/Rust function returning a raw pointer yields a **zero-length** `MemorySegment` in FFM; calling `reinterpret(byteSize, arena, cleanup)` is a restricted unsafe operation that re-introduces C-level UB if the Rust/C side frees or resizes the buffer early.
5. **Critical Downcall Starvation**: Functions linked with `Linker.Option.critical(true)` (heap access) must be short, non-blocking, and **never** perform upcalls into Java or block on locks/I/O, or they can stall GC safepoints across the JVM.

## 6. Comparative Matrix: FFM vs. JNI (`jni-rs`) vs. `UniFFI` vs. JNA (`2026`)

| Dimension                | Project Panama FFM (`JEP 454`)                                                                  | Raw JNI (`jni-rs` `0.22.5`)                                           | `UniFFI` (`0.32` Kotlin)                    | JNA                                      |
| :----------------------- | :---------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------- | :------------------------------------------ | :--------------------------------------- |
| **Runtime Support**      | Desktop/Server JVM (`JDK 22+` / `25` LTS), GraalVM 25 Native Image                              | All JVMs **plus Android ART**                                         | Desktop JVM (via JNA/JNI) & **Android ART** | Desktop JVM & Android (slower)           |
| **C/Rust Glue Required** | **Zero** C wrapper (consumes Rust `extern "C"` `.so`/`.dll` + `cbindgen` header via `jextract`) | High (`jni-rs` glue, `AttachGuard`, MUTF-8, pending-exception guards) | Low (generated from Rust proc-macros / UDL) | Zero C glue (reflection/libffi)          |
| **Memory Safety**        | Bounds-checked `MemorySegment` + deterministic `Arena`                                          | Manual; UB crashes JVM/ART                                            | Generated FFI buffer serialization          | Manual; easy to crash on struct mismatch |
| **Call Overhead**        | Lowest (`~12%` faster than JNI when `static final` cached)                                      | Low (hot-path baseline on Android)                                    | Moderate (buffer copy/serialization)        | High (avoid hot loops)                   |
| **Native Access Gate**   | `--enable-native-access` (`JEP 472`)                                                            | `--enable-native-access` on JDK 24+ (`JEP 472`); unrestricted on ART  | Inherits JNI/JNA gate on JDK 24+            | Inherits JNI/libffi gate on JDK 24+      |

## 7. Cross-Platform, Wasm & Android Implications

- **Android ART (`id` Mobile)**: Android ART does **not** ship `java.lang.foreign` ([Shreyansh Lodha, Sep 2025](https://staticvar.dev/post/kn-jni-jna-ffm/)). Attempting to target FFM from shared Kotlin code breaks Android builds. Android apps calling Rust (`id`, `OpenBLAS`, `iroh`) must continue using **JNI (`jni-rs` `0.22.5` or `UniFFI` `0.32` JNI backend)** while satisfying Android's 16KB ELF `PT_LOAD` alignment floor.
- **Wasm (`id` Web / `Roc` Playground)**: FFM is strictly a JVM-to-native-ABI mechanism and does not apply to Wasm runtimes (where Wasm Component Model / WIT `wit-bindgen` or `wasm-bindgen` governs host boundaries).
- **Desktop/Server JVM & Kotlin Multiplatform**: For any JVM-based desktop/server tool or KMP JVM target running on JDK 25 LTS, FFM + `jextract` eliminates JNA's reflection overhead and removes the need to compile per-OS JNI C shims—letting Java/Kotlin load the exact same Rust `#[no_mangle] extern "C"` or `Roc` C-ABI `.so`/`.dll`/`.dylib` directly.

## 8. Concrete Relevance & Actionable Thresholds for `developing-today/code`

1. **`id` Android & KMP Boundaries**:
   - **Do not migrate `id` Android bindings to FFM**: ART lacks `java.lang.foreign`. Keep `id` Android on `UniFFI` / `jni-rs` (`0.22.5`) and gate any future desktop JVM KMP backend behind an `expect`/`actual` split (`FFM` on JDK 25+ desktop, `JNI` on Android ART).
   - **JDK 24/25 CI Hygiene**: Any Gradle/JVM test harness in `developing-today/code` loading native Rust/JNI libraries on JDK 24/25+ should pass `--enable-native-access=ALL-UNNAMED` (or named module flags) and run `jnativescan` so future `--illegal-native-access=deny` defaults do not break CI unexpectedly.
2. **`Roc` Host C-ABI & Rust DLL Plugins**:
   - Because `Roc` platforms and Rust `cdylib` crates expose clean `extern "C"` symbols + `cbindgen` headers, **any JVM host calling a `Roc` or Rust library on JDK 25+** can consume the `.so`/`.dll` directly via `jextract` + FFM with zero JNI C shim—using `Arena.ofConfined()` for request-scoped structs and `Linker.Option.critical(true)` only for pure, non-blocking leaf kernels.
3. **OpenBLAS / Numerical Kernels from JVM**:
   - If JVM tooling ever invokes `OpenBLAS` or `faer` via C ABI, FFM's zero-copy `MemorySegment` + critical heap downcalls eliminate JNI's 2D array copy bottleneck (`2–4x` faster than Java Vector API in embedding benchmarks).

## 9. Newly Discovered Related Items & Research Queue

- **OpenJDK `JEP 471` (`sun.misc.Unsafe` Memory-Access Removal) & Netty/Chronicle Migration (`2025`–`2026`)**: Tracking how off-heap JVM networking/storage libraries transition from `Unsafe` to FFM `MemorySegment` under JDK 25 LTS.
- **Java Vector API (`jdk.incubator.vector`) vs. Rust/C SIMD via FFM (`2025`–`2026`)**: Deep dive into Project Valhalla value-type prerequisites for Vector API graduation vs. calling Rust `faer`/`pulp` SIMD kernels through FFM critical downcalls.

## 10. Primary References

- [OpenJDK — `JEP 454`: Foreign Function & Memory API](https://openjdk.org/jeps/454)
- [OpenJDK — `JEP 472`: Prepare to Restrict the Use of JNI](https://openjdk.org/jeps/472)
- [OpenJDK Bug Tracker — `JDK-8331672`: Implement JEP 472](https://bugs.openjdk.org/browse/JDK-8331672)
- [LWJGL 3 Releases (Aug 2026 — JDK 25+ FFM Default & GraalVM Native Image)](https://github.com/LWJGL/lwjgl3/releases)
- [Quarkus Status — GraalVM Native Image FFM UpCall/DownCall Build Items (`#53423`)](https://status.quarkus.io/)
- [Elide Documentation — Java 25 Compiler & Integrated `jextract` FFM Bindings (Nov 2026)](https://elide.help/docs/toolchain/jvm/javac)
- [Java Code Geeks — Project Panama's FFM API in Production: Replacing JNI & Benchmarks (Mar 2026)](https://www.javacodegeeks.com/2026/03/project-panamas-ffm-api-in-production-replacing-jni-without-writing-c-wrappers.html)
- [ResearchGate — Evaluating the Performance of Java Vector API vs. JNI & Project Panama FFM in Vector Embeddings Operations](https://www.researchgate.net/publication/391209636_Evaluating_the_performance_of_Java_Vector_API_in_Vector_Embeddings_Operations)
- [Shreyansh Lodha — Four Doors, One Party: Kotlin Native, JNI, JNA & FFM (Android ART Gap, Sep 2025)](https://staticvar.dev/post/kn-jni-jna-ffm/)
- [Coding Steve — Calling C from Python, Java (FFM), Rust, and Go (Jun 2026)](https://stevenpg.com/posts/calling-c-functions-from-other-languages/)
- [GitHub `wickra-lib/wickra` CHANGELOG (Oct 2026 — FFM Critical Heap Downcalls)](https://github.com/wickra-lib/wickra/blob/main/CHANGELOG.md)
- [The HDF Group — HDF5 Audit Report (`jextract` FFM Bindings, Aug 2026)](https://www.hdfgroup.org/wp-content/uploads/2026/09/HDF5_SHINES_2026_001.pdf)
