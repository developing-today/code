# Gradle `9.9.2`–`9.9.4` & AGP `9.4.1` Migration Checklist for `id-android`

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b045`)
- **Date**: 2026-12-25
- **Next Refresh**: 2027-06-25
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Gradle `9.9.2` Release Notes (Nov 19, 2026)](https://docs.gradle.org/9.9.2/release-notes.html)
  - [Gradle `9.9.4` Release Notes (Dec 10, 2026)](https://docs.gradle.org/9.9.4/release-notes.html)
  - [Gradle User Manual — Upgrading Within Gradle 9.x.y](https://docs.gradle.org/current/userguide/upgrading_version_9.html)
  - [Gradle Newsletter (November 2026)](https://newsletter.gradle.org/2026/11)
  - [Android Gradle Plugin `9.0.1` Release Notes (Jan 2026)](https://developer.android.com/build/releases/agp-9-0-0-release-notes)
  - [Android Gradle Plugin `9.4.0` Release Notes (Sep 2026)](https://developer.android.com/build/releases/agp-9-4-0-release-notes)
  - [Android Gradle Plugin `9.5.0` Release Notes (Oct/Dec 2026)](https://developer.android.com/build/releases/agp-9-5-0-release-notes)

## 1. Executive Summary

Upgrading `id-android` (and sibling Android shells such as Launchpad and ROC Arcade Android hosts) onto **Gradle `9.9.4+`** and **Android Gradle Plugin (`AGP`) `9.4.1`** (or evaluating `AGP 9.5.0`) captures incremental Kotlin DSL compilation (up to **65% faster** script recompilation after `buildSrc`/included-build edits), stricter R8 defaults (`android.r8.strictFullModeForKeepRules=true`, `android.r8.optimizedResourceShrinking=true`), and built-in Kotlin support (`android.builtInKotlin=true`) ([Gradle 9.9.4 Release Notes](https://docs.gradle.org/9.9.4/release-notes.html), [AGP 9.0 Release Notes](https://developer.android.com/build/releases/agp-9-0-0-release-notes)).

Crucially, while this checklist originated around `Gradle 9.9.2` (Nov 19, 2026), primary release notes through **December 10, 2026** show that **`9.9.2` is no longer a sufficient security floor**: `9.9.3` (Nov 27, 2026) patched a `9.9.2` daemon-directory startup regression on RAM disks/TMPFS (`#39909`), and **`9.9.4`** patched two additional vulnerabilities including a **9.3 Critical Kotlin DSL plugin accessor code injection** flaw and an **8.9 High `includeModule` regex repository filter** flaw ([Gradle 9.9.4 Release Notes](https://docs.gradle.org/9.9.4/release-notes.html)). The lowest-risk migration therefore pins the wrapper directly to **`Gradle 9.9.4+`** first, then executes the AGP `9.4.1` DSL, R8, and Configuration Cache transition in isolated, reversible commits.

## 2. History, Security Train & Version Matrix (`9.9.0` → `9.9.4` & `AGP 9.0` → `9.5`)

| Component & Release   | Release Date | Mandatory Compatibility / Security Delta                                                                                                                                                                                                                                                                  | Migration Impact on `id-android`                                                                                                                                                                |
| :-------------------- | :----------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Gradle `9.9.0`**    | Nov 6, 2026  | Embedded Kotlin `2.4.21`; incremental Kotlin DSL compilation; wrapper preserves custom `gradle-wrapper.properties`; Problems API group/ID rename; built-in Ant deprecated (removed in Gradle 10)                                                                                                          | Fastest local script-edit loop; breaks custom HTML scrapers on CC/Problems reports                                                                                                              |
| **Gradle `9.9.1`**    | Nov 10, 2026 | Fixes 3 CVEs: version catalog accessor code injection (**9.3 Critical**), daemon registry trust (**8.6 High**), stale daemon port squatting (**7.0 High**)                                                                                                                                                | Mandatory baseline for any project importing published version catalogs                                                                                                                         |
| **Gradle `9.9.2`**    | Nov 19, 2026 | Fixes 4 High CVEs: SFTP host-key non-verification (**8.9**), transitive snapshot verification bypass (**8.8**), TestKit predictable temp dir (**7.0**), brief daemon-registry readability (**7.0**); fixes `#39756` (401 plugin marker) and `#39729` (included-build dep check)                           | Introduces `#39909` startup failure when `GRADLE_USER_HOME` sits on TMPFS/RAM disk                                                                                                              |
| **Gradle `9.9.3`**    | Nov 27, 2026 | Fixes `#39909` (`OwnerOnlyFiles.createOwnerOnlyDirectory` failure on RAM disk / TMPFS)                                                                                                                                                                                                                    | Required for ephemeral TMPFS CI runners (e.g., Nix/Fleet build sandboxes)                                                                                                                       |
| **Gradle `9.9.4`**    | Dec 10, 2026 | Fixes 2 CVEs: Kotlin DSL plugin accessor code injection (**9.3 Critical**), repository `includeModule` regex matching (**8.9 High**)                                                                                                                                                                      | **Recommended wrapper floor (`9.9.4+`)**; carries all 9 security fixes                                                                                                                          |
| **AGP `9.0`–`9.4.1`** | Jan–Sep 2026 | Requires Gradle `>= 9.6.0`, Build Tools `36.0.0`, JDK `17+`, default NDK `28.2.13676358`, max API `37`; removes `BaseExtension`/legacy variant API; `android.builtInKotlin=true` (KGP `>= 2.2.10` runtime dep); `android.newDsl.optOut=:module` escape hatch; dynamic-feature 1:1 variant parity warnings | Eliminates separate `org.jetbrains.kotlin.android` plugin; requires explicit R8 `<init>()` keep audit; Gradle `9.8.0+` emits `Configuration.setVisible()` deprecation warnings with AGP `9.4.1` |
| **AGP `9.5.0`**       | Oct/Dec 2026 | Adds App memory budgets; clears Gradle `9.8.0+` `Configuration.setVisible()` deprecations seen on AGP `9.4.1`                                                                                                                                                                                             | Natural follow-up once `9.4.1` stabilizes                                                                                                                                                       |

## 3. Architecture, State Model & Staged Migration Sequence

Treating the upgrade as a **four-gate linear state machine** isolates build-tool regressions from AGP DSL and R8 runtime behavior:

### Gate 1 — Wrapper & Supply-Chain Baseline (`Gradle 9.9.4+`)

1. Pin wrapper to **`9.9.4`** with explicit `--gradle-distribution-sha256-sum` and verify JDK `17+` on both developer machines and Fleet CI runners.
2. Confirm `gradle/actions` in GitHub Actions is `>= v6.4.1` (remediating `GHSA-chpw-2mqm-95cc` in dependency submission) ([Gradle Newsletter Nov 2026](https://newsletter.gradle.org/2026/11)).
3. Audit any custom `GradleException` subclasses for the new `ResolutionProvider` (`getResolutions(): List<String>`, `addResolution(String): void`) signature changes introduced in `9.9.0` ([Upgrading Within Gradle 9.x.y](https://docs.gradle.org/current/userguide/upgrading_version_9.html)).
4. Confirm no build scripts depend on Gradle's deprecated built-in Ant classes (scheduled for removal in Gradle 10).

### Gate 2 — AGP `9.4.1` New DSL & Built-In Kotlin

1. Remove explicit `id("org.jetbrains.kotlin.android")` plugin applications in Android subprojects; rely on `android.builtInKotlin=true` (default in AGP 9.0+, bringing a runtime dependency on KGP `2.2.10+`) ([AGP 9.0 Release Notes](https://developer.android.com/build/releases/agp-9-0-0-release-notes)).
2. Replace removed legacy APIs with `androidComponents.onVariants`:
   - `BaseExtension` / `applicationVariants` / `variantFilter` / `dexOptions` / `BaseExtension.registerTransform` → `ApplicationExtension` + `androidComponents`
   - `AndroidComponentsExtension.finalizeDSl` → `finalizeDsl`
   - `Component.transformClassesWith` / `setAsmFramesComputationMode` → `Instrumentation.*`
   - `Variant.minSdkVersion` / `targetSdkVersion` / `maxSdkVersion` → `minSdk` / `targetSdk` / `maxSdk`
   - `ComponentBuilder.enabled` → `enable`; `VariantOutput.enable` → `enabled`
3. If a third-party convention plugin fails with `ClassCastException` against `ApplicationExtensionImpl`, scope a temporary per-module escape hatch (`android.newDsl.optOut=:legacy-module` introduced in AGP `9.4.0`, scheduled for removal in AGP 10.0) rather than disabling the new DSL globally ([AGP 9.4.0 Release Notes](https://developer.android.com/build/releases/agp-9-4-0-release-notes)).
4. If dynamic feature modules are used, check for flavor-dimension parity warnings and test with `android.enforceDynamicFeatureVariantMatching=true` ahead of AGP 10.0 enforcement.

### Gate 3 — R8 Strict Full Mode & Native `.so` Packaging Audit

1. **Strict Keep Rules**: AGP 9 flips `android.r8.strictFullModeForKeepRules=true` (`-keep class A` no longer implicitly keeps `-keep class A { <init>(); }`) and `android.r8.optimizedResourceShrinking=true`. Audit all JNI bridge classes, Parcelables, and reflection-instantiated classes in `id-android` to ensure explicit `<init>` keep rules exist before shipping a release APK/AAB ([AGP 9.0 Release Notes](https://developer.android.com/build/releases/agp-9-0-0-release-notes)).
2. **NDK Pinning**: AGP `9.4.0` defaults to NDK `28.2.13676358` (16 KB ELF aligned by default). Explicitly pin `android.ndkVersion` (e.g., `28.2.13676358` or `r30`) so Rust `cargo-ndk` and Gradle CMake/AGP share the exact same NDK toolchain.
3. **Compile SDK Floor**: AGP 9 requires library consumers to use the same or higher `compileSdk` unless `AarMetadata.minCompileSdk` is set explicitly.

### Gate 4 — Configuration Cache, Problems API & Custom `cargo-ndk` Tasks

1. Enable `org.gradle.configuration-cache=true` in `gradle.properties`, leveraging Gradle 9's graceful downgrade where needed while tracking incompatible plugins.
2. Audit custom `cargo-ndk` / Rust `.so` Gradle `Exec` tasks: declare explicit `@InputDirectory` / `@InputFiles` (`Cargo.toml`, `Cargo.lock`, `src/`) and `@OutputDirectory` (`build/rustJniLibs/<variant>`), avoid capturing `Project` references at execution time, and pass `PATH` / `ANDROID_NDK_HOME` via `ValueSource` or `providers.environmentVariable(...)` so Configuration Cache entries reuse cleanly.
3. Consume build diagnostics via the **Problems API** (Tooling API) rather than scraping Configuration Cache or Problems HTML reports, whose embedded data format changed in Gradle `9.9.0` ([Upgrading Within Gradle 9.x.y](https://docs.gradle.org/current/userguide/upgrading_version_9.html)).

## 4. Failure Modes, Trade-Offs & Performance

| Failure Mode                                                                    | Trigger Condition                                                                             | Detection & Mitigation                                                                             |
| :------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------- |
| **TMPFS / RAM-Disk Daemon Startup Crash (`#39909`)**                            | Running Gradle `9.9.2` with `GRADLE_USER_HOME` on TMPFS / exFAT RAM disk                      | Skip `9.9.2` and pin **`9.9.4+`** (`9.9.3` fixed `OwnerOnlyFiles.createOwnerOnlyDirectory`)        |
| **Runtime `NoSuchMethodError` / `InstantiationException` on JNI or Reflection** | `android.r8.strictFullModeForKeepRules=true` drops implicit `<init>()` on `-keep class` rules | Add explicit `{ <init>(...); }` keep rules; run instrumented smoke tests against `assembleRelease` |
| **Plugin `ClassCastException` on `BaseExtension`**                              | Unmigrated third-party plugin casting `project.extensions.getByName("android")`               | Upgrade plugin or temporarily isolate via `android.newDsl.optOut=:<module>`                        |
| **`Configuration.setVisible()` Deprecation Noise**                              | Pairing Gradle `9.8.0+`/`9.9.x` with AGP `9.4.1`                                              | Expected warning documented in AGP `9.5.0` notes; track upgrade to AGP `9.5.0+`                    |
| **Configuration Cache Misses on `cargo-ndk`**                                   | Reading `System.getenv()` or `project.file()` directly during configuration                   | Route env vars through `providers.environmentVariable` and isolate Cargo outputs per variant       |

### Benchmarks & Performance Expectations

- **Kotlin DSL Incremental Compilation**: Gradle `9.9.0`–`9.9.4` release notes report up to **65% faster** Kotlin DSL script recompilation after `buildSrc` or included-build changes in large multi-project builds ([Gradle 9.9.4 Release Notes](https://docs.gradle.org/9.9.4/release-notes.html)).
- **Configuration Cache Reuse**: AndroidX and large (~600-module) adopters report **3.75x** cache-size reduction from string deduplication and ~**50%** faster configuration with parallel load/store (see parent deep dive). For smaller single-app repos like `id-android`, absolute wall-clock savings will be smaller in seconds, but cache hit reliability across repeated `cargo-ndk` + APK iterations eliminates redundant configuration overhead.

## 5. Cross-Platform, Wasm & Android Implications

- **Linux / Nix / Fleet CI Builders**: Ephemeral TMPFS workspaces in Nix/Fleet builders directly benefit from `Gradle 9.9.3`/`9.9.4` fixing `#39909`, while Gradle `9.9.2`'s SFTP and transitive snapshot verification fixes harden offline/mirrored CI caches.
- **Android 16 KB Page-Size & NDK Alignment**: Pinning AGP `9.4.1` (default NDK `28.2.13676358`, max API 37) pairs cleanly with our [16 KB ELF alignment CI gate](../runtimes/android-16kb-page-alignment-ci-gate-for-rust-and-sdl3.md) and R8 full-mode optimization.
- **Wasm & Non-Android Targets**: Unaffected by AGP, though any shared Kotlin Multiplatform (KMP) modules targeting Android + Wasm/JS must use the dedicated Android Gradle Library Plugin for KMP rather than combining `org.jetbrains.kotlin.multiplatform` with `com.android.library` in the same subproject.

## 6. Evidence Classification

### Verified Facts

- Gradle `9.9.2` (Nov 19, 2026) fixed 4 High security vulnerabilities (SFTP host-key verification, transitive snapshot verification bypass, TestKit temp dir, daemon registry brief readability) and `#39756`/`#39729`; `9.9.1` fixed 3 vulnerabilities including 9.3 Critical version-catalog accessor injection ([Gradle 9.9.2 Release Notes](https://docs.gradle.org/9.9.2/release-notes.html)).
- Gradle `9.9.4` (Dec 10, 2026) fixed 2 additional vulnerabilities—9.3 Critical Kotlin DSL plugin accessor code injection and 8.9 High `includeModule` regex matching—and preserves custom `gradle-wrapper.properties` ([Gradle 9.9.4 Release Notes](https://docs.gradle.org/9.9.4/release-notes.html)).
- AGP `9.0`–`9.4.0` removes `BaseExtension` and legacy variant APIs, flips `android.builtInKotlin`, `android.r8.strictFullModeForKeepRules`, and `android.r8.optimizedResourceShrinking` to `true`, requires Gradle `>= 9.6.0` / Build Tools `36.0.0` / JDK 17 / default NDK `28.2.13676358`, supports up to API 37, and adds `android.newDsl.optOut` and dynamic-feature 1:1 variant parity checks ([AGP 9.0 Release Notes](https://developer.android.com/build/releases/agp-9-0-0-release-notes), [AGP 9.4.0 Release Notes](https://developer.android.com/build/releases/agp-9-4-0-release-notes)).
- AGP `9.5.0` release notes confirm Gradle `9.8.0+` reports `Configuration.setVisible()` deprecations with AGP `9.4.1` ([AGP 9.5.0 Release Notes](https://developer.android.com/build/releases/agp-9-5-0-release-notes)).

### Vendor / Community Claims

- Gradle claims up to **65% faster** Kotlin DSL script recompilation after `buildSrc`/included-build edits in large multi-project builds ([Gradle 9.9.4 Release Notes](https://docs.gradle.org/9.9.4/release-notes.html)).
- Community reporting documents that `9.9.3` (Nov 27, 2026) specifically resolved `#39909` (`OwnerOnlyFiles.createOwnerOnlyDirectory` on RAM disk / FreeBSD TMPFS) and notes minor matrix drift between JetBrains Kotlin and Gradle compatibility tables ([Medium — Gradle 9.9.4 Analysis](https://medium.com/@ai.prikshit/your-gradle-9-9-0-wrapper-is-nine-security-fixes-behind-b2d0b2de403a)).

### Speculation & Open Prototype Questions

- Exact build-time delta for `id-android` (small module count + Rust `cargo-ndk` JNI task) under Gradle `9.9.4` + Configuration Cache has not yet been benchmarked in CI.
- Whether `id-android` should jump directly to AGP `9.5.0` instead of `9.4.1` to eliminate `Configuration.setVisible()` warnings depends on plugin ecosystem compatibility during the first dry-run PR.

## 7. Relevance to `developing-today/code`

- **`id` (`id-android`)**: Execute the four-gate checklist to move `id-android` onto **Gradle `9.9.4+`** and **AGP `9.4.1`**, explicitly auditing JNI/reflection keep rules under `android.r8.strictFullModeForKeepRules=true` and verifying Configuration Cache inputs on `cargo-ndk` tasks.
- **Launchpad**: Any Android launcher/host wrapper sharing `id-android` convention plugins should adopt `android.builtInKotlin=true` and `androidComponents.onVariants` in lockstep so shared `buildSrc` logic benefits from `9.9.x` incremental Kotlin DSL compilation.
- **Roc & ROC Arcade (`#28437`)**: Android SDL3/wgpu hosts built via Gradle inherit AGP `9.4.1`'s default NDK `28.2.13676358` (16 KB aligned) and should pair this upgrade with automated ELF/zipalign gates.
- **Fleet & Super**: Pinning `Gradle 9.9.4+` on Fleet CI runners prevents `#39909` TMPFS daemon crashes and closes all 9 late-2026 Gradle security advisories; Super's local dev wrapper scripts should pass `--gradle-distribution-sha256-sum` and avoid scraping CC/Problems HTML output.

## 8. Related Research

- Primary deep dive: [Gradle `9.0`–`9.9.2` & AGP `9.0`–`9.4.1` (2025–2026)](./gradle-90-to-992-and-agp-90-to-941-configuration-cache-isolated-projects-kotlin-dsl-incremental-and-security-advisories-2026.md)
- Android optimization: [Android R8 Full Mode & ART DEX Layout Optimization for `id-android`](./android-r8-full-mode-repackageclasses-and-art-dex-layout-optimization-for-id-android-2026.md) and [Android 16 KB Page-Size Enforcement](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
- Companion CI gate: [Android 15/16 16 KB ELF `LOAD` Alignment CI Gate for Rust `cdylib` & `SDL3` APKs](../runtimes/android-16kb-page-alignment-ci-gate-for-rust-and-sdl3.md)
