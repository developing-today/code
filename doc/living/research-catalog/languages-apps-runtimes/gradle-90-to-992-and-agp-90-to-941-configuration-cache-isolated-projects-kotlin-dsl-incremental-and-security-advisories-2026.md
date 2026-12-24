# Gradle `9.0`–`9.9.2` & Android Gradle Plugin (`AGP 9.0`–`9.4.1`, 2025–2026): Configuration Cache, Isolated Projects, Kotlin DSL Incremental Compilation & Security Advisories

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b045`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Gradle — What's New in Gradle 9](https://gradle.org/whats-new/gradle-9/)
  - [Gradle `9.8.0` Release Notes (Sep 24, 2026)](https://docs.gradle.org/9.8.0/release-notes.html)
  - [Gradle `9.9.0` Release Notes (Nov 6, 2026)](https://docs.gradle.org/9.9.0/release-notes.html)
  - [Gradle User Manual — Upgrading Within Gradle 9.x.y](https://docs.gradle.org/current/userguide/upgrading_version_9.html)
  - [Gradle at 600 Modules: AGP 9 & Configuration Bottlenecks (Oct 14, 2026)](https://medium.com/@ramadan123sayed/gradle-at-600-modules-configuration-is-the-bottleneck-and-the-fixes-have-a-required-order-87738a338bfe)

## Executive Summary

Between August 2025 and late 2026, **Gradle `9.0` through `9.9.2`** and **Android Gradle Plugin (AGP) `9.0` through `9.4.1`** overhauled the Android/JVM build pipeline around **Configuration Cache**, **Isolated Projects**, **incremental Kotlin DSL compilation**, and a **mandatory new AGP DSL with built-in Kotlin**. While these releases cut configuration and script-recompilation latency dramatically (up to 50–65% in large multi-module builds), late-2026 patch releases (`9.8.1`, `9.9.1`, `9.9.2`) also remediated high- and critical-severity supply-chain and daemon-hijacking advisories, making `9.9.2+` a mandatory security baseline for Android CI and developer machines.

## Gradle `9.0` -> `9.9.2` Platform Evolution

| Release                         | Date         | Platform & Performance Milestones                                                                                                                                                                                                                                                                                                                                                     |
| :------------------------------ | :----------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`9.0.0`**                     | Aug 2025     | Java 17+ required; Kotlin 2 & Groovy 4; Semantic Versioning; Configuration Cache promoted to preferred execution mode (default in `gradle init`, graceful auto-downgrade for incompatible plugins); removed `--build-file` (`-b`)                                                                                                                                                     |
| **`9.8.0`**                     | Sep 24, 2026 | Java 27 daemon & toolchain support; Maven mirror reuse; Plugin Portal **Isolated Projects** compatibility declarations; Problems API with RFC 9457 dependency details & clickable terminal hyperlinks; automatic slow system-clock detection                                                                                                                                          |
| **`9.9.0`**                     | Nov 6, 2026  | Embedded **Kotlin `2.4.21`**; **incremental Kotlin DSL script compilation** (up to **65% faster** recompilation after `buildSrc`/included-build changes); non-method JUnit Platform `--tests` filtering (ArchUnit/Spek); wrapper preserves customized `gradle-wrapper.properties`; Eclipse Buildship Isolated Projects support; Markdown User Manual & Securing Gradle Builds chapter |
| **`9.8.1` / `9.9.1` / `9.9.2`** | Late 2026    | Security patch train closing daemon-registry, stale-daemon, TLS-fallback, and transitive snapshot dependency-verification vulnerabilities                                                                                                                                                                                                                                             |

### Configuration Cache Performance & Trade-Offs

Gradle 9 builds directly on the late-8.x Configuration Cache optimizations—machine-key **cache encryption**, **dependency verification** invalidation, **string deduplication** (reported by AndroidX as a **3.75x** cache-size reduction), and **parallel load/store** (reported by a ~600-module adopter as cutting configuration time by **50%**, from 2m4s to 55s, while shrinking cache size from 700 MB to 400 MB). Graceful downgrade in Gradle 9 lets teams enable Configuration Cache permanently even when an occasional third-party plugin lags behind, while preparing for default-on enforcement in Gradle 10. Note that Gradle `9.9.0` also changed the internal embedded HTML data format of Configuration Cache and Problems reports; automation should consume the supported **Problems API** via Tooling API rather than scraping HTML.

## Android Gradle Plugin (`AGP 9.0`–`9.4.1`) Breaking Changes

AGP `9.4.0`/`9.4.1` requires **Gradle `9.6.0` minimum**, **Build Tools `36.0.0`**, **JDK 17**, and supports up to **API level 37**. Three structural shifts dominate migration:

1. **Mandatory New DSL**: `BaseExtension` and legacy variant APIs (`applicationVariants`, `variantFilter`, `dexOptions`, `BaseExtension.registerTransform`) are removed—unmigrated convention plugins fail with `ClassCastException` against `ApplicationExtensionImpl`. `android.newDsl=false` is a temporary escape hatch scheduled for removal in AGP 10.0.
2. **Built-In Kotlin Default (`android.builtInKotlin=true`)**: Projects no longer apply `org.jetbrains.kotlin.android` separately. Kotlin Multiplatform (KMP) projects must migrate to the dedicated **Android Gradle Library Plugin for KMP**, as `org.jetbrains.kotlin.multiplatform` is incompatible with `com.android.library`/`com.android.application` in the same subproject.
3. **Strict Optimization & Packaging Defaults**: AGP 9 flips multiple defaults to `true`: `android.uniquePackageNames`, `android.useAndroidx`, `android.enableAppCompileTimeRClass`, `android.onlyEnableUnitTestForTheTestedBuildType`, `android.proguard.failOnMissingFiles`, **`android.r8.optimizedResourceShrinking`**, and **`android.r8.strictFullModeForKeepRules`**—while removing density split APKs and embedded Wear OS support, and previewing the **Fused Library Plugin**.

## 2026 Gradle Security Advisories (Why `9.9.2+` Is Required)

| Advisory Class                                                | Severity | Fixed In           | Impact                                                                               |
| :------------------------------------------------------------ | :------- | :----------------- | :----------------------------------------------------------------------------------- |
| Version catalog accessor code injection                       | Critical | 9.x security fix   | Malicious version-catalog publishers could execute arbitrary code during build       |
| Repository TLS handshake failure fallback                     | High     | `9.8.1`            | Silent fallback to next repository on TLS failure enables downgrade/substitution     |
| Project-supplied daemon registry & stale daemon addresses     | High     | `9.9.1`            | Attacker host deserialization or local build-secret theft / code execution           |
| Transitive snapshot dependency-verification bypass            | High     | `9.9.2`            | Dependency verification skipped transitive snapshots, admitting unverified artifacts |
| SFTP host-key non-verification & TestKit predictable temp dir | High     | 9.x security train | Server impersonation/credential theft and local TestKit code execution               |

## Relevance to `developing-today/code`

For `id-android`, upgrading to **Gradle `9.9.2+`** and **AGP `9.4.1`** directly aligns with our R8 full-mode optimization and 16 KB page-size work: `android.r8.strictFullModeForKeepRules=true` and `android.r8.optimizedResourceShrinking=true` become defaults, while incremental Kotlin DSL compilation and Configuration Cache keep local/CI feedback loops fast and protected against `9.9.1`/`9.9.2` daemon and dependency-verification vulnerabilities.

## Related Research

- Starter synthesis: [Gradle `9.9.2` & AGP `9.4.1` Migration Checklist for `id-android`](./gradle-992-and-agp-941-migration-checklist-for-id-android-2026.md)
- Android R8 & startup profiling: [Android Jetpack Benchmark (`1.4`–`1.6-alpha04`), Baseline Profiles & R8](./android-jetpack-benchmark-14-to-16-alpha04-baseline-startup-profiles-artmetric-and-r8-optimization-2026.md) and [Android R8 Full Mode & ART DEX Layout Optimization for `id-android`](./android-r8-full-mode-repackageclasses-and-art-dex-layout-optimization-for-id-android-2026.md)
- Native `.so` packaging: [Android 16 KB Page-Size Enforcement (`NDK r28`, Rust/Zig `.so` Packaging)](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
