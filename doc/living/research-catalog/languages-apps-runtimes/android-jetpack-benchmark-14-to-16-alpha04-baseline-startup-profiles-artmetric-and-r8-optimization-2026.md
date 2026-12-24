# Android Jetpack Benchmark (`1.4.0`–`1.5.0` & `1.6.0-alpha04`), Baseline/Startup Profiles, `ArtMetric`, and R8 Optimization (2026)

- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Stage**: `r2` (Deep Dive)
- **Batch**: `research-library-lane3-b044-v1`
- **Last Verified**: 2026-12-23
- **Issue Reference**: `Refs #20785`

## Executive Summary

Across `1.4.0` (July 30, 2025), **stable `1.5.0`** (September 9, 2026), and **`1.6.0-alpha04`** (December 16, 2026), [Android Jetpack Benchmark](https://developer.android.com/jetpack/androidx/releases/benchmark) matured into a full-stack performance verification pipeline covering macrobenchmarks, microbenchmarks, Perfetto trace querying, Baseline/Startup Profile generation, and unrooted clock locking. Combined with [Baseline Profiles](https://developer.android.com/topic/performance/baselineprofiles/overview) and aggressive R8 optimization, teams can eliminate cold-start JIT stalls and DEX layout misses before release.

For `id-android` and any Android host built in `developing-today/code`, three 2026 shifts matter immediately: **AGP 9.0+ native DSL support** for the Baseline Profile Gradle plugin (`1.5.0`), **`ArtMetric` compatibility with AGP/R8 9.1+ `-repackageclasses`** (`1.5.0-alpha05`), and **unrooted fixed-performance clock locking + Perfetto heap profiling** (`1.6.0-alpha01`–`alpha04`).

## Release Evolution (`1.4.0` -> `1.5.0` -> `1.6.0-alpha04`)

| Release                       | Date                  | Headline Capabilities & Breaking/Behavior Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| :---------------------------- | :-------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`1.4.0`**                   | 2025-07-30            | Standalone `androidx.benchmark:benchmark-traceprocessor` (also usable on Desktop JVM); **`ArtMetric`** to detect JIT compilation & unoptimized class loading; experimental **Startup Insights**; multi-process `BaselineProfileRule`; coroutine-based `BenchmarkRule` (fewer CI ANRs); API 34+ `CompilationMode.None()` 5-second delay workaround to corrupt ART runtime image; Kotlin 2.0 + JSpecify nullness annotations (`-Xjspecify-annotations=strict`); API 36 `pgrep -a` fix                                                                                                                                                                         |
| **`1.5.0`** (Stable)          | 2026-09-09            | Macrobenchmark integrates **UiAutomator 2.4** (`MacrobenchmarkScope` extends `UiAutomatorTestScope`); **AGP 9.0** Baseline Profile Gradle Plugin support (no longer requires `newDsl=false`); partial **KMP** (`com.android.kotlin.multiplatform.library`) baseline-profile support (`baselineProfile { variants { androidMain { from(...) } } }` from `alpha02`); `ArtMetric` updated for **AGP/R8 9.1+ `-repackageclasses`** (`alpha05`); **`androidx.benchmark.requireAot=true` default** (`alpha07`); **Perfetto v56.0** traceprocessor + in-process `PerfettoCapture`/`PerfettoTraceRule` merging (`beta01`); big/little core sizes recorded in traces |
| **`1.6.0-alpha01`–`alpha04`** | 2026-10 to 2026-12-16 | **`:lockClocks` uses fixed performance mode on unrooted physical devices** (`alpha01`, unrooted failure fix in `alpha03`, `b/586452771`); **`MemoryProfilingConfig`** in `ExperimentalConfig` for Perfetto heap profiling in macrobenchmarks (`alpha01`); `PerfettoTraceRule` category toggling & buffered `PerfettoOutput` (`alpha02`); **JDK 25** build transition (`alpha02`); `BlackHole`/`CpuCounterJni` R8 keep rules moved to `benchmark-common` (`alpha03`); Gradle `Project`-object dependency notation fix (`alpha04`)                                                                                                                            |

Source: [Android Jetpack Benchmark Releases](https://developer.android.com/jetpack/androidx/releases/benchmark).

## Deep-Dive Mechanisms

### 1. Verifying AOT Coverage with `ArtMetric` and `requireAot=true`

- **`ArtMetric` (`1.4.0`+)** measures JIT compilation activity and unoptimized class loading during macrobenchmark runs, turning "did my Baseline Profile actually cover startup?" into a deterministic regression gate.
- In **`1.5.0-alpha05`**, `ArtMetric` was updated to recognize class-loading patterns under **AGP/R8 9.1+ `-repackageclasses`**, avoiding false-negative profile diagnostics when R8 flattens package hierarchies.
- Starting in **`1.5.0-alpha07`**, `androidx.benchmark.requireAot=true` became the default, preventing silent benchmark noise from partially interpreted runs.

### 2. Baseline Profiles, Startup Profiles & R8 Full Optimization

- [Baseline Profiles](https://developer.android.com/topic/performance/baselineprofiles/overview) pre-compile hot classes and methods via ART Cloud Profiles on install/update, avoiding interpreter and JIT warm-up on first launch.
- **Startup Profiles** guide R8/D8 DEX layout optimization so cold-start classes pack contiguously into the primary `classes.dex`, reducing page faults on flash storage.
- **Company-Reported Production Impact**: In a 2025 Phase 1 rollout, Grab reported that migrating from a legacy ProGuard config to `proguard-android-optimize.txt` paired with Baseline and Startup Profiles yielded **~25% fewer ANRs**, **16% smaller download size**, and **~27% faster cold start** ([Grab R8 & Baseline Profiles Case Study](https://medium.com/@androidlab/how-grab-cut-anrs-by-32-an-r8-and-baseline-profiles-checklist-for-faster-app-startup-a596d37568a2) — _company-reported case study_).

### 3. Perfetto Integration & Unrooted Device Benchmarking (`1.5.0`–`1.6.0-alpha04`)

- `androidx.benchmark:benchmark-traceprocessor` (`1.4.0`+, upgraded to **Perfetto v56.0** in `1.5.0-beta01`) runs PerfettoSQL queries directly in JVM/CI tests without shelling out to external binaries.
- `1.5.0-beta01` merges in-process `PerfettoCapture` and `PerfettoTraceRule` traces, aligning cleanly with native Rust/C++ ATrace spans emitted by JNI libraries.
- `1.6.0-alpha01`–`alpha03` unlock **`:lockClocks` on unrooted physical devices** via fixed performance mode and add **`MemoryProfilingConfig`** for Perfetto native/Java heap profiling inside macrobenchmarks—critical for diagnosing Rust/Zig `.so` allocation spikes alongside ART heap growth.

## Relevance to `developing-today/code` (`id-android`)

1. **Unified Native + ART Trace Pipeline**: Pair Jetpack Benchmark's `benchmark-traceprocessor` and `PerfettoTraceRule` with our native Perfetto/ATrace instrumentation documented in [Perfetto v59 Android/Linux Tracing & PerfettoSQL](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md) and [Perfetto Rust SDK & Android ATrace for `id` and ROC Arcade](./perfetto-rust-sdk-and-android-atrace-for-id-and-roc-arcade.md).
2. **AGP 9.0 & 16 KB Page Size Alignment**: Combine AGP 9.0 Baseline Profile generation with 16 KB ELF `PT_LOAD`/`RELRO` alignment checks ([Android 16 KB Page Size Enforcement 2025–2027](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)).
3. **Follow-Up R8/DEX Audit**: Track R8 full mode, `-repackageclasses`, and JNI keep-rule hygiene in [Android R8 Full Mode, `-repackageclasses` & ART DEX Layout Optimization (r1 Starter)](./android-r8-full-mode-repackageclasses-and-art-dex-layout-optimization-for-id-android-2026.md).

## Related Research

- **Companion `r1` Starter**: [Android R8 Full Mode, `-repackageclasses` & ART DEX Layout Optimization for `id-android` (2026)](./android-r8-full-mode-repackageclasses-and-art-dex-layout-optimization-for-id-android-2026.md)
- **Existing Lane 3 Cross-Links**:
  - [Android 16 KB Page Size Enforcement (2025–2027): NDK r28, ELF PT_LOAD/RELRO Alignment & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [Perfetto v59 Android/Linux Tracing, Rust SDK & PerfettoSQL (2026)](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
  - [Perfetto Rust SDK and Android ATrace for `id` and ROC Arcade](./perfetto-rust-sdk-and-android-atrace-for-id-and-roc-arcade.md)
