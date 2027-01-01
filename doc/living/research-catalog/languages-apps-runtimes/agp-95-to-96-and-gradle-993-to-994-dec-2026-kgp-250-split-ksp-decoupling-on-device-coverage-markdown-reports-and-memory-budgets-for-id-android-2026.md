# AGP `9.5.0`–`9.6.0` & Gradle `9.9.3`–`9.9.4` (Oct–Dec 2026): KGP `2.5.0`/`2.2.10` Rich-Constraint Split, KSP Decoupling, On-Device Coverage, Markdown Test Reports & Per-Process App Memory Budgets for `id` Android

- **Revision**: `r1` (deep dive — extends [Gradle `9.0`–`9.9.2` & AGP `9.0`–`9.4.1`](./gradle-90-to-992-and-agp-90-to-941-configuration-cache-isolated-projects-kotlin-dsl-incremental-and-security-advisories-2026.md))
- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b178-v1`)
- **Date**: 2026-12-30
- **Next Refresh**: 2027-06-30
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Android Gradle Plugin `9.5.0`–`9.5.3` Release Notes (Android Developers, Oct–Dec 2026)](https://developer.android.com/build/releases/agp-9-5-0-release-notes)
  - [Android Gradle Plugin `9.6.0` Release Notes (Android Developers, Dec 17, 2026)](https://developer.android.com/build/releases/agp-9-6-0-release-notes)
  - [Gradle `9.9.4` Release Notes (Gradle, Dec 10, 2026)](https://docs.gradle.org/current/release-notes.html)
  - [Gradle `9.9.3` Release Notes (Gradle, Nov 27, 2026)](https://docs.gradle.org/9.9.3/release-notes.html)
  - [What's New in Kotlin `2.5.0` (Kotlin Documentation, Dec 2, 2026)](https://kotlinlang.org/docs/whatsnew25.html)
  - [Kotlin Release History & Security Support (Kotlin Documentation)](https://kotlinlang.org/docs/releases.html)

## Executive Summary

Between October and December 2026, **Android Gradle Plugin (AGP) `9.5.0`–`9.5.3`**, **AGP `9.6.0`**, and **Gradle `9.9.3`–`9.9.4`** reshaped the Android build and security baseline beyond the `9.4.1` / `9.9.2` snapshot previously cataloged for `developing-today/code`.

Three shifts directly govern `id` Android (`API 37`, Rust/UniFFI + Kotlin/Compose) CI and developer workflows:

1. **Mandatory Gradle `9.9.4` Security Floor**: Gradle `9.9.4` (Dec 10, 2026) patches a **9.3 Critical** code-injection vulnerability in Kotlin DSL plugin accessors and an **8.9 High** regex-matching flaw in repository content filters (`includeModule`), plus CVEs in Apache Commons Codec (`1.23.0`), Apache MINA SSHD (`2.20.1`), and `dd-plist` (`1.31`). Because AGP `9.6.0` raises the minimum Gradle version to `9.9.3`, any `id` Android build targeting AGP `9.5.3` or `9.6.0` should pin **`gradle-wrapper.properties` to `9.9.4`** immediately.
2. **AGP `9.6.0` KGP Split & KSP Decoupling**: AGP `9.6.0` separates its **default Kotlin Gradle Plugin (KGP) `2.5.0`** from its **minimum supported KGP `2.2.10`** via Gradle rich version constraints (`prefer("2.5.0")` + `reject("(,2.2.10)")`), removes the `android.builtInKotlin=false` + `strictly(...)` downgrade escape hatch for `< 2.2.10`, and drops AGP's runtime constraint on KSP (which previously pinned `2.2.10-2.0.2`). Builds using built-in Kotlin without an explicit KGP declaration automatically jump to **Kotlin `2.5.0`** (Dec 2, 2026) and must migrate KSP to a Kotlin-independent **`2.3.x`** release (e.g., `2.3.16`).
3. **High-Leverage CI & Runtime Additions**: AGP `9.5.0`–`9.5.2` adds **per-process App memory budgets** (pairing directly with Android 17's memory limiter), **automated JUnit 5 backup/restore testing**, and critical fixes for **L8 `mapping.txt` truncation** (Issue `#532206373`) and **Isolated Projects `implementation(project(...))`** (Issue `#582417470`). AGP `9.6.0` adds **on-device instrumented code coverage** (eliminating build-time JaCoCo class instrumentation from the app APK), **unified HTML coverage/test dashboards**, and **AI-agent-friendly Markdown test reports (`report.md`)**.

## Version & Compatibility Matrix (`AGP 9.4.1` -> `9.5.3` -> `9.6.0`)

| Component                           | AGP `9.4.1` (Prior Baseline)       | AGP `9.5.0`–`9.5.3` (Stable, Oct–Dec 2026)      | AGP `9.6.0` (Preview/RC, Dec 2026)                         |
| :---------------------------------- | :--------------------------------- | :---------------------------------------------- | :--------------------------------------------------------- |
| **Max Android API Level**           | API 37                             | API 37                                          | API 37                                                     |
| **Gradle (Min / Default)**          | `9.6.0` / `9.6.0`                  | `9.6.0` / `9.6.0` (pin **`9.9.4`** for CVEs)    | **`9.9.3`** / `9.9.3` (pin **`9.9.4`** for CVEs)           |
| **SDK Build Tools (Min / Default)** | `36.0.0` / `36.0.0`                | `36.0.0` / `36.0.0`                             | **`37.0.0`** / `37.0.0`                                    |
| **Default NDK**                     | `28.2.13676358`                    | `28.2.13676358` (overrideable to r29–r31)       | `28.2.13676358` (overrideable to r29–r31)                  |
| **JDK (Min / Default)**             | `17` / `17`                        | `17` / `17` (JDK 25 `generateReleaseRFile` fix) | `17` / `17`                                                |
| **KGP (Min / Default)**             | `2.2.10` (auto-upgraded `<2.2.10`) | `2.2.10` (auto-upgraded `<2.2.10`)              | **`2.2.10` min / `2.5.0` default** (`reject("(,2.2.10)")`) |
| **KSP Runtime Constraint**          | Constrained to `2.2.10-2.0.2`      | Constrained to `2.2.10-2.0.2`                   | **Removed** (use Kotlin-independent KSP `2.3.x`)           |

## Gradle `9.9.3` & `9.9.4` Security & Stability Delta

Extending the security table in [Gradle `9.0`–`9.9.2` & AGP `9.0`–`9.4.1`](./gradle-90-to-992-and-agp-90-to-941-configuration-cache-isolated-projects-kotlin-dsl-incremental-and-security-advisories-2026.md):

| Release     | Date         | Security Advisories & Bug Fixes                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| :---------- | :----------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`9.9.3`** | Nov 27, 2026 | Fixes startup failure introduced in `9.9.2` when `GRADLE_USER_HOME` resides on an ImDisk RAM disk (relevant for ephemeral Windows CI runners). Retains all `9.9.1`/`9.9.2` security fixes (version catalog accessor code execution **9.3 Critical**, daemon registry trust **8.6 High**, port squatting **7.0 High**, SFTP host-key bypass **8.9 High**, transitive snapshot verification skip **8.8 High**, TestKit predictable temp dir **7.0 High**, daemon registry creation race **7.0 High**). |
| **`9.9.4`** | Dec 10, 2026 | Patches **Code injection in Kotlin DSL plugin accessors (9.3 Critical)** and **Repository content filter `includeModule` regex matching (8.9 High)**. Upgrades vulnerable bundled dependencies: **Apache Commons Codec `1.23.0`** (`CVE-2026-119078`), **Apache MINA SSHD `2.20.1`** (`CVE-2026-94002`, `CVE-2026-94029`, `CVE-2026-77185`, `CVE-2026-93994`), and **`dd-plist 1.31`** (`GHSA-xjjv-qfjr-95c3`, `GHSA-mw7c-28pj-jpmr`, `GHSA-vqvm-6237-5phf`).                                        |

Note on wrapper upgrades: starting in Gradle `9.9.0+`, `./gradlew :wrapper --gradle-version=9.9.4 && ./gradlew :wrapper` preserves customized `gradle-wrapper.properties` values (distribution type, network timeouts, retries, URL validation, paths) instead of resetting them to defaults, though `distributionUrl` is regenerated for the new version.

## AGP `9.5.0`–`9.5.3` Deep Dive (Current Stable Train)

### 1. Per-Process App Memory Budgets

AGP `9.5.0` adds build-system support for declaring per-process `<memory-budget>` elements inside `<processes>` (aligning with Android 17's memory limiter / AnonSwap enforcement and Wear OS 7.1 watch-specific budgets). For `id` Android—which hosts a Rust native core via UniFFI/JNI alongside Compose UI—declaring explicit memory budgets lets CI and device telemetry catch native/ART heap regressions before Android 17's memory limiter terminates background or foreground processes. Pair this with the runtime analysis in [Android 17 ART Runtime Performance & Memory Limiter](./android-17-art-runtime-performance-2026-generational-cmc-time-based-gc-deliqueue-lock-free-messagequeue-and-memory-limiter-anonswap-for-id-2026.md).

### 2. Automated Backup and Restore Testing (`testOptions.backupTests`)

Enabled via `android.experimental.testSuiteSupport=true` and `android.experimental.enableBackupTest=true` in `gradle.properties`, AGP `9.5.0-alpha09+` builds and executes JUnit 5 suites on connected devices that populate app state, trigger local/cloud/device-to-device backup and restore flows, and verify restored data integrity in an HTML report. For `id`'s local-first identity keys, encrypted stores, and SQLite/Iroh blobs, this provides a reproducible gate to confirm that sensitive key material is properly excluded from cloud backup while non-secret preferences and state restore cleanly.

### 3. Critical Production & CI Bug Fixes (`9.5.0`–`9.5.2`)

Several fixes in `9.5.0`–`9.5.2` eliminate silent release-build and multi-module regressions present in `9.2`–`9.4.1`:

- **L8 Desugaring `mapping.txt` Destruction (`Issue #532206373`, fixed in `9.5.0`)**: `l8DexDesugarLib` previously read a full (~366 MB) R8 obfuscation `mapping.txt` and overwrote it with a 25-byte `# L8 Desugaring Mapping` stub, breaking crash symbolication in production. Upgrading to `9.5.0+` is mandatory for any release build combining R8 full mode with core library desugaring.
- **`optimization { enable = true }` Variant Visibility (`Issue #556343682`, fixed in `9.5.0`)**: AGP `9.3.0`'s new `optimization { enable = true }` DSL failed to propagate to `ApplicationVariant.isMinifyEnabled`, breaking custom convention plugins that inspect minification state.
- **Isolated Projects & Fat AAR Regressions (`Issues #582417470`, `#581925548`, `#572377862`, fixed in `9.5.2`)**: Resolves impending Isolated Projects failures on `implementation(project(...))`, restores Java resource merging for fat AARs with multiple nested JARs, and fixes `generate<Variant>ComposePreviewRunfiles` configuration crashes on `tasks --all` in Compose apps.
- **Gradle `9.8+` & JDK 25 Compatibility (`Issues #565740572`, `#560282299`, `#553121473`, fixed in `9.5.0`)**: Eliminates `Configuration.setVisible(boolean)` deprecation failures under Gradle `9.8+` and cleans up `generateReleaseRFile` warnings on JDK 25.
- **Lint SARIF Output (`Issue #546124524`, fixed in `9.5.0`)**: Fixes invalid JSON emitted by `SarifReporter` when a `LintFix` contains an ending no-edit alternative (unblocking GitHub/Forgejo SARIF code-scanning uploads).
- **KMP AndroidX Sources (`Issue #549072996`, fixed in `9.5.0`)**: Downloads KMP AndroidX sources without requiring a dummy non-KMP module.
- **`9.5.1` & `9.5.3`**: Maintenance patch releases with no newly tagged public issue tracker entries (`9.5.3` is the current stable patch as of Dec 2026).

## AGP `9.6.0` Deep Dive (Upcoming Minor Release)

### 1. Separated Default (`2.5.0`) and Minimum (`2.2.10`) KGP Rich Constraints

AGP `9.6.0` publishes Gradle module metadata declaring `prefer("2.5.0")` and `reject("(,2.2.10)")` for `org.jetbrains.kotlin:kotlin-gradle-plugin`:

- **Implicit Built-In Kotlin Upgrade**: Projects relying on AGP's built-in Kotlin without an explicit KGP version automatically move from KGP `2.2.10` to **`2.5.0`** (bringing Stable Kotlin/Wasm, default-on unused return value checking in `check` mode, name-based destructuring in only-syntax mode, and Java 28 bytecode support).
- **Hard Floor at `2.2.10`**: Any plugin or module requesting KGP `< 2.2.10` now **fails dependency resolution** rather than auto-upgrading, and the AGP `9.0`–`9.5` escape hatch (`android.builtInKotlin=false` + `version { strictly(...) }`) is rejected.
- **Centralized Pinning (`settings.gradle.kts`, `9.6.0-alpha06+`)**: When using the Android settings plugin, `android { kotlinGradlePluginVersion = "2.5.0" }` aligns all Kotlin Gradle plugins and buildscript classpaths via `org.jetbrains.kotlin:kotlin-gradle-plugins-bom` (note: does not apply to `buildSrc` or included builds).
- **Two Subtle Traps When Pinning KGP `< 2.5.0`**:
  1. **`buildSrc` / Included-Build Metadata Mismatch**: AGP `9.6.0-alpha09+` requires Gradle `9.9.3+`, which bundles **Kotlin `2.4.21`** in `gradleApi()`. Because KGP `2.2.x` can only read Kotlin metadata up to `2.3`, Kotlin convention plugins in `buildSrc` or included builds applying `org.jetbrains.kotlin.jvm` at `2.2.x` fail with an incompatible metadata error. Those plugin builds must use **KGP `2.3.0+`** (precompiled `kotlin-dsl` scripts are unaffected).
  2. **`--warning-mode=fail` Breakage**: KGP `< 2.3.20` invokes Gradle APIs deprecated in `9.9.3+`, failing strict CI builds unless upgraded to `2.5.0` (or at least `2.3.20+`).

### 2. Removal of Runtime Version Constraint on KSP (`9.6.0-alpha04+`)

AGP `9.0`–`9.5` enforced a runtime constraint pinning `com.google.devtools.ksp:symbol-processing-gradle-plugin` to `2.2.10-2.0.2`. AGP `9.6.0` removes this constraint completely, aligning with KSP `2.3.0+` decoupling KSP versions from Kotlin compiler versions. Projects still declaring Kotlin-prefixed KSP coordinates (e.g., `2.2.10-2.0.2`) will fail or mismatch once default KGP jumps to `2.5.0`; upgrade to **KSP `2.3.x`** (latest `2.3.16`, Dec 16, 2026) _before_ adopting AGP `9.6.0`.

### 3. On-Device Code Coverage Agent (`9.6.0-alpha01+`)

Enabled via `android.experimental.androidTest.coverage.useOnDeviceAgent=true` and `android.experimental.reportAggregationSupport=true`:

- Replaces build-time JaCoCo bytecode instrumentation with a runtime coverage agent (`com.android.tools.test:coverage-agent`, version-matched to AGP) bundled into the **test APK** rather than the app APK.
- Eliminates JaCoCo transform overhead during debuggable instrumented builds and avoids mutating app DEX bytecode (keeping coverage runs closer to uninstrumented ART/R8 behavior).
- Requirements: debuggable app variant and device running **Android 9 (API 28)+**. Generates standard HTML/XML reports via `create{Variant}AndroidTestCoverageReport`.

### 4. Unified Coverage Dashboards, `testOptions.customSuites`, & AI-Friendly Markdown Test Reports (`report.md`)

- **Markdown Test Reports (`9.6.0-alpha04+`)**: Setting `android.experimental.testOptions.enableMarkdownReport=true` + `android.experimental.reportAggregationSupport=true` causes AGP to emit `report.md` alongside every HTML test report (listing pass/fail counts, failure stack traces, and Compose screenshot diff/missing-reference links), and `testAllSuites` consolidates all module suites into one report. This is explicitly designed for **AI coding agents and headless CI logs** without parsing JUnit XML or HTML.
- **Unified HTML Dashboards (`9.6.0-alpha05+`)**: Consolidates unit, instrumented, and multi-variant coverage/test results across modules into a single dashboard.
- **`testOptions.customSuites` Expansion**: Adds `hostJar.enableAndroidResources` for JVM Robolectric tests, `testApk` support in `com.android.library` modules, managed device groups (`targetDevices`), `--tests` filtering, `AgpTestSuiteTarget.configureTestTasks`, and Compose screenshot coverage.
- **Build-Cache Determinism Fixes (`9.6.0-alpha01`–`alpha03`)**: Fixes non-deterministic `Lint ThreadConstraint` partial results across JVMs (Issue `#575549246`), broken Lint cache on moved sources (Issue `#566069554`), unsafe system property reads in R8 tasks (Issue `#567815521`), and `shrinkResources` with library APKs (Issue `#206104792`), plus printing direct report links from `analyzeReleaseR8Config` (Issue `#567487269`).

## Actionable Recommendations for `developing-today/code` (`id` Android & `roc-arcade`)

1. **Immediate Security Bump (All Android Builds)**: Upgrade `gradle-wrapper.properties` to **Gradle `9.9.4`** now (safe drop-in over `9.9.2`, closes the 9.3 Critical Kotlin DSL accessor injection and 8.9 High `includeModule` regex filter CVEs).
2. **Stable AGP Bump (`9.4.1` -> `9.5.3`)**: Move `id` Android from AGP `9.4.1` to **`9.5.3`** to pick up the L8 `mapping.txt` corruption fix (`#532206373`), Isolated Projects `implementation(project(...))` fix (`#582417470`), and SARIF Lint JSON fix (`#546124524`), while keeping NDK pinned explicitly (`r29`–`r31` for 16 KB page alignment — see [Android NDK `r29`–`r31-beta1` Audit](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)).
3. **Pre-AGP `9.6.0` Readiness Checklist**:
   - Migrate any Kotlin-prefixed KSP declarations to **KSP `2.3.16+`**.
   - Align `kotlin`, `org.jetbrains.kotlin.plugin.compose`, and `org.jetbrains.kotlin.plugin.serialization` to **`2.5.0`** (or declare `kotlinGradlePluginVersion` explicitly in `settings.gradle.kts` if staging the Kotlin `2.5.0` jump separately, keeping `buildSrc` on KGP `>= 2.3.20`).
   - Bump SDK Build Tools to **`37.0.0`** when adopting AGP `9.6.0`.
4. **High-Value Experimental Flags to Trial in `id` Android CI**:
   - Enable `android.experimental.testOptions.enableMarkdownReport=true` + `android.experimental.reportAggregationSupport=true` on AGP `9.6.0` so automated agents and CI summaries consume `report.md` directly.
   - Trial `android.experimental.androidTest.coverage.useOnDeviceAgent=true` to strip JaCoCo bytecode instrumentation from instrumented test APKs.
   - Evaluate `<memory-budget>` declarations (`AGP 9.5+`) and `testOptions.backupTests` for `id`'s local-first identity/storage boundaries.

## Cross-References

- [Gradle `9.0`–`9.9.2` & AGP `9.0`–`9.4.1` Deep Dive](./gradle-90-to-992-and-agp-90-to-941-configuration-cache-isolated-projects-kotlin-dsl-incremental-and-security-advisories-2026.md)
- [Gradle `9.9.2` & AGP `9.4.1` Migration Checklist for `id` Android](./gradle-992-and-agp-941-migration-checklist-for-id-android-2026.md)
- [Compose Multiplatform `1.10`–`1.13` & Kotlin `2.2.20`–`2.5.0`](./compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)
- [Android 17 ART Runtime Performance & Memory Limiter](./android-17-art-runtime-performance-2026-generational-cmc-time-based-gc-deliqueue-lock-free-messagequeue-and-memory-limiter-anonswap-for-id-2026.md)
- [Android NDK `r29`–`r31-beta1` (API 37) Audit](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)
- [Android R8 Full Mode & ART DEX Layout Optimization](./android-r8-full-mode-repackageclasses-and-art-dex-layout-optimization-for-id-android-2026.md)
- [Android Jetpack Benchmark `1.4`–`1.6-alpha04`](./android-jetpack-benchmark-14-to-16-alpha04-baseline-startup-profiles-artmetric-and-r8-optimization-2026.md)
- [`rndk` & `cargo-rapk` vs `cargo-ndk` + Gradle Packaging Trade-Offs](./rndk-025-and-cargo-rapk-vs-cargo-ndk-412-gradle-2025-2026-pure-rust-android-apk-packaging-tradeoffs-2026.md)
