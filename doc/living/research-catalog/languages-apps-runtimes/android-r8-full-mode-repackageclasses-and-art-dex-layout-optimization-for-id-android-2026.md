# Android R8 Full Mode, `-repackageclasses`, and ART DEX Layout Optimization for `id-android` (2026)

- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Stage**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Batch**: `research-library-lane3-b044-v1`
- **Last Verified**: 2026-12-23
- **Issue Reference**: `Refs #20785`

## Scope & Motivation

Paired with [Android Jetpack Benchmark (`1.4.0`–`1.5.0` & `1.6.0-alpha04`), Baseline/Startup Profiles & R8](./android-jetpack-benchmark-14-to-16-alpha04-baseline-startup-profiles-artmetric-and-r8-optimization-2026.md), this starter tracks the compiler-side mechanics of **R8 full mode** (`proguard-android-optimize.txt`), **AGP/R8 9.1+ `-repackageclasses`**, and **Startup Profile-driven DEX layout optimization** for Kotlin/JNI Android apps such as `id-android`.

## Key Questions for `r2` Promotion

1. **JNI & Reflection Keep Rules**: Document minimal, non-leaky `-keep` rules for Rust/Zig JNI bridges and `kotlinx.serialization` under R8 full mode without disabling class merging or `-repackageclasses`.
2. **Startup Profile DEX Packing**: Measure primary `classes.dex` cold-start locality improvements and verify zero JIT regressions using Jetpack Benchmark `1.5.0+` `ArtMetric` with `androidx.benchmark.requireAot=true`.
3. **AGP 9.0–9.1 Migration Checklist**: Catalog DSL changes, Baseline Profile Gradle plugin configuration without `newDsl=false`, and `benchmark-common` R8 keep-rule consolidation (`1.6.0-alpha03`).
4. **Native `.so` + DEX Size Budget**: Coordinate APK/AAB shrinking with 16 KB ELF alignment overhead ([Android 16 KB Page Size Enforcement 2025–2027](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)).

## Cross-Links

- **Parent `r2` Deep Dive**: [Android Jetpack Benchmark (`1.4.0`–`1.5.0` & `1.6.0-alpha04`), Baseline/Startup Profiles, `ArtMetric`, and R8 Optimization (2026)](./android-jetpack-benchmark-14-to-16-alpha04-baseline-startup-profiles-artmetric-and-r8-optimization-2026.md)
- **Related Lane 3 Note**: [Android 16 KB Page Size Enforcement (2025–2027)](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
