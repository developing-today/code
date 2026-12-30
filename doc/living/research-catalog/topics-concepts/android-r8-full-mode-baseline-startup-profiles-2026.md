# Android Startup & ANR Engineering (2025–2026): R8 Full Mode, Baseline Profiles & Startup Profiles

- **Slug**: `android-r8-full-mode-baseline-startup-profiles-2026`
- **Category**: `topics-concepts`
- **Lane**: `lane-3 (languages-apps-runtimes)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [R8 Configuration Analyzer & Keep-Rule Hygiene CI](../software-tools/r8-configuration-analyzer-android-ci.md)
  - [UX, Mobile Controls & Accessibility](../crosscutting/ux-mobile-accessibility.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)

## 1. Executive Summary & Verified Production Impact

On Android (API 28+), cold-start latency and Application Not Responding (ANR) spikes immediately after weekly app releases are overwhelmingly caused by **uncompiled DEX bytecode executing in ART's interpreter/JIT before Cloud Profiles aggregate**. Combining **R8 Full Mode** + **Baseline Profiles** + **Startup Profiles** (DEX layout optimization) eliminates this post-release regression window:

- **Google Android Developers Baseline Benchmarks**: R8 rule rewriting increases Baseline Profile method coverage by **~30%** (+**~15%** app performance), and **Startup Profiles** (reordering startup code into primary `classes.dex`) add **another ~15–30%** faster startup on top of Baseline Profiles alone.
- **Grab Production Case Study (Oct 19, 2026, 10M+ LoC app)**:
  - _Phase 1 (R8 compat optimizations + Baseline & Startup Profiles)_: **~25% fewer ANRs**, **16% smaller download size**, **~27% faster cold start** (12 pts from R8, 15 pts from Baseline Profiles).
  - _Phase 2 (R8 Full Mode)_: **Additional 10% ANR drop** (~32% cumulative), **14% further download size reduction**, **10% faster cold start**.
  - _Phase 3 (R8 Configuration Analyzer CI keep-rule cleanup)_: **Extra ~3.6% size reduction**.
- **Meta Production Case Study (Oct 2025)**: Custom user-data-driven Baseline Profiles improved critical Android app metrics by **up to 40%** across Meta's family of apps.

## 2. Architecture: Baseline Profiles vs. Startup Profiles vs. R8

1. **Profile Capture (`androidx.baselineprofile` + Macrobenchmark)**: Profiles (`baseline-prof.txt`, `startup-prof.txt`) are captured against an **unobfuscated, unoptimized** build via `AndroidJUnit4` Macrobenchmark tests covering cold launch and critical user journeys (e.g., Jetpack Compose initial composition and scrolling).
2. **R8 Rule Rewriting & DEX Layout Optimization**: During release builds (`proguard-android-optimize.txt` + R8 Full Mode), R8 automatically rewrites human-readable profile rules to match obfuscated class/method names and packs `startup-prof.txt` classes into primary `classes.dex` to minimize page faults during cold launch.
3. **Install-Time Partial AOT (`assets/dexopt/baseline.prof`)**: Google Play ships the compiled binary profile alongside the APK; ART AOT-compiles hot startup/rendering methods **at install time**, before the user ever taps the icon, and later merges real-world Cloud Profiles.

## 3. Failure Modes & R8 Full Mode Breakage Checklist

Enabling R8 Full Mode aggressively strips metadata and inlines members, causing **runtime crashes** unless audited:

- **Default Constructors Stripped**: Classes instantiated reflectively via `getDeclaredConstructor().newInstance()` fail unless `<init>()` is explicitly kept.
- **Generic `Signature` Attributes Stripped**: Libraries like **Gson `TypeToken`** throw `IllegalStateException` unless generic signatures are kept (prefer compile-time `kotlinx.serialization` over reflection-heavy Gson).
- **Visibility Widening / Inlining**: R8 may change member visibility to inline aggressively, breaking reflection expecting `private` fields/methods.
- **Kotlin Reflection**: Requires keeping `RuntimeVisibleAnnotations` and `kotlin.Metadata` when `kotlin-reflect` is used.
- **Profile Staleness & Multi-DEX Overflow**: Libraries cannot contribute a **Startup Profile** (only the app module can), benefits shrink if startup code overflows `classes.dex`, and profiles go stale unless regenerated automatically in release CI.

## 4. Cross-Platform, Rust/JNI & Wasm Implications

- **Rust + Kotlin/Compose Android Apps**: While native Rust `.so` libraries (compiled with 16 KB ELF page alignment) execute native machine code directly, the **Kotlin/Jetpack Compose UI shell and UniFFI/JNI bridge classes** still suffer cold-start ART interpretation jank unless covered by Baseline + Startup Profiles and explicit R8 keep rules for JNI entry points.

## 5. Relevance to `developing-today/code` (Android Apps, `id`, `Launchpad`)

- **Default Android Release Template**: Standardize every Android app in `developing-today/code` on: (1) `kotlinx.serialization` (zero reflection), (2) R8 Full Mode from day one, (3) an `androidx.baselineprofile` Macrobenchmark generator module run in release CI, and (4) R8 Configuration Analyzer keep-rule checks ([see starter draft](../software-tools/r8-configuration-analyzer-android-ci.md)).

## 6. Primary Citations & Links

- [Android Developers — Baseline Profiles & Startup Profiles Overview](https://developer.android.com/topic/performance/baselineprofiles/overview)
- [How Grab Cut ANRs by 32%: R8 Full Mode & Baseline Profiles Checklist (Nov 2026)](https://medium.com/@androidlab/how-grab-cut-anrs-by-32-an-r8-and-baseline-profiles-checklist-for-faster-app-startup-a596d37568a2)
- [Meta Engineering — Accelerating Android Apps with Baseline Profiles (Oct 2025)](https://engineering.fb.com/2025/10/01/android/accelerating-our-android-apps-with-baseline-profiles/)
