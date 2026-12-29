# Android R8 Full Mode, `-repackageclasses` & ART DEX Layout Optimization for `id-android` (2026)

- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Stage**: `r2` (Promoted Deep Dive)
- **Batch**: `am-prom-android-r8-full-mode-art-dex-20261228-v1`
- **Last Verified**: `2026-12-28`
- **Issue Reference**: `Refs #20785`

## 1. Executive Summary

By late 2026, Android's release compiler pipeline (**AGP 9.0–9.5 + R8 full mode**) has shifted from opt-in code shrinking to aggressive default whole-program optimization: **AGP 9.0** removed legacy `proguard-android.txt`, enabled optimized resource shrinking by default, added `-processkotlinnullchecks` and dependency keep-rule filtering, and stabilized the new DSL; **AGP 9.1** enabled **`-repackageclasses`** (flattening obfuscated classes into the unnamed top-level package) by default; and **AGP 9.3** introduced the standalone **R8 Configuration Analyzer** task and `.keep` source sets ([Android Developers — Enable App Optimization with R8](https://developer.android.com/topic/performance/app-optimization/enable-app-optimization); [Android Developers — Global Options](https://developer.android.com/topic/performance/app-optimization/global-options)).

Paired with **Startup Profiles** (which instruct R8 to pack cold-start classes contiguously into primary `classes.dex`) and **Jetpack Benchmark `1.5.0`–`1.6.0-alpha04`** (`ArtMetric` aware of `-repackageclasses`, `androidx.benchmark.requireAot=true` by default, and `benchmark-common` keep-rule consolidation), `id-android` can eliminate cold-start page faults and JIT stalls while preserving lean JNI boundaries to Rust/Zig 16 KB-aligned `.so` libraries ([Create Startup Profiles](https://developer.android.com/topic/performance/startupprofiles/dex-layout-optimizations); [Confirm Startup Profiles](https://developer.android.com/topic/performance/baselineprofiles/confirm-startup-profiles); [Jetpack Benchmark Releases](https://developer.android.com/jetpack/androidx/releases/benchmark)).

## 2. Architecture, Compiler Mechanics & Pipeline State Model

### 2.1 R8 Full Mode Pipeline Stages

R8 compiles Java/Kotlin bytecode (`.class`) directly to Dalvik Executable (`.dex`) in a single whole-program pass ([Enable App Optimization with R8](https://developer.android.com/topic/performance/app-optimization/enable-app-optimization)):

1. **Reachability & Tree Shaking**: Traces live entry points (Android manifest components, explicit `-keep` rules, and Jetpack Keep annotations) to prune unreachable classes, fields, methods, and — with AGP 9.0+'s default optimized resource shrinking — unreferenced resources.
2. **Whole-Program Logical Optimizations**: Under **full mode** (default since AGP 8.x, mandatory optimization file `proguard-android-optimize.txt` in AGP 9.0+), R8 assumes code does not perform undeclared reflection, enabling aggressive method inlining, devirtualization, horizontal/vertical class merging, `-allowaccessmodification` (widening `private`/`package-private` visibility to unlock cross-package inlining), and **`-processkotlinnullchecks`** (`remove_message` by default in AGP 9.0+, rewriting Kotlin `Intrinsics` null checks to `getClass()` without bulky error-string constants, or `remove` to drop them entirely) ([Global Options](https://developer.android.com/topic/performance/app-optimization/global-options)).
3. **Obfuscation & Default `-repackageclasses` (AGP 9.1+)**: Moves obfuscated classes into the unnamed default package (`a`, `b`, `c`) rather than preserving package prefixes (`a.b.c`), shrinking DEX string pools and class-descriptor tables. Opt-out is `-dontrepackage` ([Global Options](https://developer.android.com/topic/performance/app-optimization/global-options)).
4. **Startup Profile-Driven DEX Layout Optimization**: Consumes human-readable unobfuscated `startup-prof.txt` rules (captured on a non-minified benchmark build), rewrites them onto the obfuscated/merged release class graph, and packs cold-start classes into the primary `classes.dex` so ART maps fewer flash pages during cold launch ([Baseline Profiles Overview](https://developer.android.com/topic/performance/baselineprofiles/overview); [Create Startup Profiles](https://developer.android.com/topic/performance/startupprofiles/dex-layout-optimizations)).

### 2.2 AGP 9.0–9.5 & Jetpack Benchmark `1.5.0`–`1.6.0-alpha04` Milestones

| Milestone                             | Release Window             | Key Compiler / Verification Shift                                                                                                                                                                                              |
| ------------------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **AGP 9.0**                           | Jan 2026                   | Built-in Kotlin default; legacy `proguard-android.txt` removed; optimized resource shrinking default; `-processkotlinnullchecks` added; `optimization.keepRules` consumer rule filtering; `-addconfigurationdebugging` removed |
| **AGP 9.1**                           | Early 2026                 | **`-repackageclasses`** into unnamed package enabled by default for apps                                                                                                                                                       |
| **AGP 9.3**                           | Jul 2026                   | Standalone **R8 Configuration Analyzer** Gradle task; `.keep` files in `src/<variant>/keepRules/`; no explicit default Android keep-rule file needed                                                                           |
| **Jetpack Benchmark `1.5.0`**         | Sep 2026                   | Baseline Profile Gradle plugin supports AGP 9.0 natively (no `newDsl=false`); `ArtMetric` updated for AGP/R8 9.1+ `-repackageclasses` (`alpha05`); **`androidx.benchmark.requireAot=true`** default (`alpha07`)                |
| **Jetpack Benchmark `1.6.0-alpha03`** | Late 2026                  | Moved `BlackHole` and `CpuCounterJni` R8 keep rules from `benchmark-junit4` to `benchmark-common` (`I10b85`); unrooted `:lockClocks` fixes                                                                                     |
| **Jetpack Keep Annotations**          | Dec 2026 (`1.0.0-alpha01`) | Conditional keep rules generated next to reflective/JNI call sites (`androidx.annotation.keep`), plus `ReflectionWithoutKeepAnnotations` lint check (requires AGP 8.7+)                                                        |

Sources: [Enable App Optimization](https://developer.android.com/topic/performance/app-optimization/enable-app-optimization), [Global Options](https://developer.android.com/topic/performance/app-optimization/global-options), [Jetpack Benchmark Releases](https://developer.android.com/jetpack/androidx/releases/benchmark), [Jetpack Keep Annotations](https://developer.android.com/topic/performance/app-optimization/jetpack-keep-annotations).

## 3. Keep-Rule Hygiene & Verification Mechanics

### 3.1 Minimal Keep Rules for JNI & Serialization

Broad rules like `-keep class com.example.** { *; }` defeat class merging, inlining, and `-repackageclasses` across entire subtrees ([Android Developers Blog — R8 Keep Rules](https://android-developers.googleblog.com/2025/11/configure-and-troubleshoot-r8-keep-rules.html)):

- **JNI Boundaries**: Keep **only** the exact Kotlin/Java class and method/field signatures invoked via `FindClass` / `GetMethodID` / `RegisterNatives` from Rust/C++, or annotate the calling boundary with **Jetpack Keep** (`androidx.annotation.keep`) so rules become conditional (if the feature is pruned, its keep target is pruned too) ([Jetpack Keep Annotations](https://developer.android.com/topic/performance/app-optimization/jetpack-keep-annotations)).
- **Kotlin Serialization**: Prefer compile-time generated `kotlinx.serialization` serializers over reflection-heavy JSON mappers (Gson/Moshi reflection) so R8 can inline and repackage model classes without broad `-keep` exemptions.
- **Filtering Toxic Third-Party Consumer Rules**: Starting in **AGP 9.0**, use `release { optimization.keepRules { ... } }` to strip overly broad consumer rules shipped inside third-party AARs ([Android Developers Blog — R8 Keep Rules](https://android-developers.googleblog.com/2025/11/configure-and-troubleshoot-r8-keep-rules.html)).
- **Reclaim Optimization on Legacy Keeps**: Where a class name must survive, append `,allowshrinking,allowobfuscation` where possible, and never leave `-dontoptimize`, `-dontobfuscate`, or `-dontshrink` in release configs.

### 3.2 Deterministic CI Verification of DEX Layout & AOT

1. **Confirm Startup Profile DEX Packing (`BUNDLE-METADATA/com.android.tools/r8.json`)**: Since AGP 8.8+, R8 writes DEX metadata into the AAB ([Confirm Startup Profiles](https://developer.android.com/topic/performance/baselineprofiles/confirm-startup-profiles)):
   - Extract `BUNDLE-METADATA/com.android.tools/r8.json` and assert `jq .dexFiles r8.json` contains a primary DEX entry with `"startup": true`.
   - Verify SHA-256 hashes of `*/dex/*.dex` in the AAB match `r8.json` `checksum` values (catching post-R8 bytecode transformers that silently clobber DEX layout).
   - Ensure startup journeys stay compact enough to fit inside primary `classes.dex` without overflowing into `classes2.dex` (note: desugared API compatibility classes always land in the final DEX file and do not participate in DEX layout optimization).
2. **Enforce AOT in Macrobenchmarks**: Keep `androidx.benchmark.requireAot=true` (default in Benchmark `1.5.0+`) and gate on `ArtMetric` so CI fails fast if a build falls back to JIT-warmed interpretation or if `-repackageclasses` drifts out of sync with profile rules.

## 4. Trade-Offs, Failure Modes & Performance

- **Startup Profile Over-Stuffing**: Adding non-critical journeys to `startup-prof.txt` bloats primary `classes.dex` past its 64K method-reference limit, spilling cold-start classes into secondary DEX files and negating flash-page locality ([Create Startup Profiles](https://developer.android.com/topic/performance/startupprofiles/dex-layout-optimizations)). Startup Profiles cannot be contributed by libraries; they must cover only the app's primary cold-start entry funnels (main launcher activity, notification cold-launch, deep links).
- **Negated Keep-Rule Footgun**: `-keep class !com.example.pkg.** { *; }` does **not** exclude `com.example.pkg` from keeping — it keeps _every other class in the entire APK_, catastrophically disabling shrinking.
- **16 KB Page Size & Native Memory Interaction**: R8 shrinks DEX/ART footprints, while Android 15+ Play Store enforcement requires **16 KB ELF `PT_LOAD` alignment** (`NDK r28+` or `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`) ([Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)). On 16 KB kernels, hard-coded 4 KB/8 KB allocator release thresholds trap entire 16 KB pages in RSS/ZRAM; Android guidance recommends scaling release thresholds via `sysconf(_SC_PAGESIZE)`, dense-first slab allocation, immediate `madvise(MADV_DONTNEED)` on large cached buffers, and zeroing on `free()` for ZRAM compressibility.
- **Benchmark & Size Gains**: Android Developers documents that Startup Profiles typically make app startup **15%–30% faster** than Baseline Profiles alone, and R8 rule rewriting increases Baseline Profile method coverage by ~30% and app performance by ~15% ([Create Startup Profiles](https://developer.android.com/topic/performance/startupprofiles/dex-layout-optimizations); [Baseline Profiles Overview](https://developer.android.com/topic/performance/baselineprofiles/overview)).

## 5. Cross-Platform, WebAssembly & Native Implications

- **Android vs. Desktop/Wasm**: R8 full mode, `-repackageclasses`, and Startup Profiles are specific to ART/DEX, but the underlying principle — separating cold-start code from lazy features and minimizing FFI/reflection surface — directly mirrors **Wasm binary splitting + `wasm-opt -Oz`** on web and **LTO/strip** on desktop.
- **Rust/Zig `.so` Pairing**: Keeping the Kotlin/Java shell thin (minimal reflection, strict JNI keep list) ensures R8 compresses the JVM/ART layer to a tiny primary `classes.dex`, leaving the bulk of APK/AAB budget and cold-start optimization focused on 16 KB-aligned native `.so` libraries and shader/asset streaming.

## 6. Evidence Quality & Claim Separation

- **Verified Facts**:
  - AGP 9.0 removed `proguard-android.txt`, enabled optimized resource shrinking by default, added `-processkotlinnullchecks`, and added consumer keep-rule filtering; AGP 9.1 enabled `-repackageclasses` by default; AGP 9.3 added the standalone R8 Configuration Analyzer task ([Enable App Optimization](https://developer.android.com/topic/performance/app-optimization/enable-app-optimization); [Global Options](https://developer.android.com/topic/performance/app-optimization/global-options)).
  - AGP 8.8+ emits `BUNDLE-METADATA/com.android.tools/r8.json` with `"startup": true` and DEX SHA-256 checksums for deterministic Startup Profile verification ([Confirm Startup Profiles](https://developer.android.com/topic/performance/baselineprofiles/confirm-startup-profiles)).
  - Jetpack Benchmark `1.5.0` added AGP 9.0 native DSL support, `-repackageclasses`-aware `ArtMetric`, and `requireAot=true` default; `1.6.0-alpha03` moved `BlackHole`/`CpuCounterJni` keep rules to `benchmark-common` ([Jetpack Benchmark Releases](https://developer.android.com/jetpack/androidx/releases/benchmark)).
  - Android 16 KB page-size guidance documents `sysconf(_SC_PAGESIZE)` scaling, dense-first allocation, and `madvise(MADV_DONTNEED)` for native allocators alongside NDK r28+ ELF alignment ([Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).
- **Vendor / Case-Study Claims**:
  - Android Developers cites **15%–30% faster** startup with Startup Profiles over Baseline Profiles alone; Grab's company-reported Phase 1 migration (cited in companion deep dive) reported ~25% fewer ANRs, 16% smaller download size, and ~27% faster cold start. Actual gains for `id-android` will vary with native `.so` load time and graphics initialization cost.
- **Speculation / Open Validation Items**:
  - Whether `Jetpack Keep` (`1.0.0-alpha01`, Dec 2026) is mature enough to replace hand-maintained JNI `.keep` files in `id-android` before its beta/stable release — particularly given its documented limitation around annotation-based reflection discovery — should be evaluated on a single JNI bridge module first.

## 7. Concrete Relevance to `developing-today/code`

| Surface                 | Concrete Engineering Action                                                                                                                                                                                                                                                                                                                                                                                      |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`id` (`id-android`)** | Target **AGP 9.1+** with R8 full mode (`proguard-android-optimize.txt` / AGP 9.3+ `optimization { enable = true }`), keep default `-repackageclasses` and `-processkotlinnullchecks remove_message`, isolate JNI entry points into a single thin bridge class with narrow `.keep` rules, and pair with 16 KB-aligned NDK r28+ Rust/Zig `.so` builds.                                                             |
| **`Roc`**               | Keep Roc-compiled arcade logic inside the native `.so` / Wasm core rather than generating reflection-heavy JVM wrappers, ensuring `id-android`'s primary `classes.dex` stays well under the 64K method ceiling for Startup Profile packing.                                                                                                                                                                      |
| **`Launchpad`**         | Add two automated Android release gates: (1) inspect `BUNDLE-METADATA/com.android.tools/r8.json` in CI to assert `"startup": true` and matching DEX SHA-256s alongside 16 KB ELF alignment checks; (2) run Jetpack Benchmark `1.5.0+` macrobenchmarks with `androidx.benchmark.requireAot=true` and `ArtMetric` (upgrading to `1.6.0-alpha03+` when adopting unrooted `:lockClocks` or `MemoryProfilingConfig`). |
| **`Super` & `Fleet`**   | Publish per-release DEX count, primary `classes.dex` fill ratio, R8 Configuration Analyzer findings, and `ArtMetric` JIT-event counts as structured build telemetry so regressions from new dependencies or toxic consumer keep rules surface immediately.                                                                                                                                                       |

## 8. Related Research & Primary Citations

- **Companion Deep Dives**:
  - [Android Jetpack Benchmark (`1.4.0`–`1.5.0` & `1.6.0-alpha04`), Baseline/Startup Profiles, `ArtMetric`, and R8 Optimization (2026)](./android-jetpack-benchmark-14-to-16-alpha04-baseline-startup-profiles-artmetric-and-r8-optimization-2026.md)
  - [Android 16 KB Page Size Enforcement (2025–2027): NDK r28, ELF PT_LOAD/RELRO Alignment & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
- **Primary Citations**:
  1. [Enable app optimization with R8 — Android Developers](https://developer.android.com/topic/performance/app-optimization/enable-app-optimization)
  2. [Add global options (R8 `-repackageclasses`, `-allowaccessmodification`, `-processkotlinnullchecks`) — Android Developers](https://developer.android.com/topic/performance/app-optimization/global-options)
  3. [Configure and troubleshoot R8 Keep Rules — Android Developers Blog](https://android-developers.googleblog.com/2025/11/configure-and-troubleshoot-r8-keep-rules.html)
  4. [Create Startup Profiles & DEX Layout Optimizations — Android Developers](https://developer.android.com/topic/performance/startupprofiles/dex-layout-optimizations)
  5. [Confirm Startup Profiles optimization (`r8.json` metadata) — Android Developers](https://developer.android.com/topic/performance/baselineprofiles/confirm-startup-profiles)
  6. [Baseline Profiles overview — Android Developers](https://developer.android.com/topic/performance/baselineprofiles/overview)
  7. [Generate keep rules from annotations (Jetpack Keep `1.0.0-alpha01`) — Android Developers](https://developer.android.com/topic/performance/app-optimization/jetpack-keep-annotations)
  8. [Jetpack Benchmark Releases (`1.5.0`–`1.6.0-alpha04`) — Android Developers](https://developer.android.com/jetpack/androidx/releases/benchmark)
  9. [Support 16 KB page sizes — Android Developers](https://developer.android.com/guide/practices/page-sizes)

## Change Log

- `r1` (2026-12-23): Initial starter draft scoped to R8 full mode, `-repackageclasses`, Startup Profiles, and Jetpack Benchmark `1.5.0`–`1.6.0-alpha03`.
- `r2` (2026-12-28): Promoted to full deep dive covering AGP 9.0–9.5 compiler shifts, `-processkotlinnullchecks`, consumer keep-rule filtering, Jetpack Keep annotations, `r8.json` Startup Profile verification, 16 KB allocator interactions, claim separation, and `id`/`Roc`/`Launchpad`/`Super`/`Fleet` engineering gates.
