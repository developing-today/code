# Gradle `9.9.2` & AGP `9.4.1` Migration Checklist for `id-android`

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b045`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

What is the minimal, lowest-risk upgrade sequence to move `id-android` onto **Gradle `9.9.2+`** and **AGP `9.4.1`** while capturing Kotlin DSL incremental compilation (up to 65% faster) and remediating late-2026 Gradle security advisories?

## Staged Migration Sequence

1. **Security Baseline First**: Bump wrapper to **Gradle `9.9.2+`** (patching `9.8.1` TLS fallback, `9.9.1` daemon-registry/stale-daemon issues, and `9.9.2` transitive snapshot verification bypass) on JDK 17+.
2. **AGP `9.4.1` DSL & Built-in Kotlin**: Remove explicit `org.jetbrains.kotlin.android` plugin applications (now default via `android.builtInKotlin=true`), replace any legacy `BaseExtension` / `applicationVariants` hooks with `androidComponents.onVariants`, and verify `android.r8.strictFullModeForKeepRules=true` + `android.r8.optimizedResourceShrinking=true` against `id-android` ProGuard/R8 rules.
3. **Configuration Cache & Problems API**: Enable Configuration Cache in `gradle.properties`, measure before/after with `--scan` and `--problems-report`, and audit any custom `cargo-ndk` / Rust `.so` Gradle tasks for Configuration Cache input declarations.

## Related Research

- Primary deep dive: [Gradle `9.0`–`9.9.2` & AGP `9.0`–`9.4.1` (2025–2026)](./gradle-90-to-992-and-agp-90-to-941-configuration-cache-isolated-projects-kotlin-dsl-incremental-and-security-advisories-2026.md)
- Android optimization: [Android R8 Full Mode & ART DEX Layout Optimization for `id-android`](./android-r8-full-mode-repackageclasses-and-art-dex-layout-optimization-for-id-android-2026.md) and [Android 16 KB Page-Size Enforcement](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
