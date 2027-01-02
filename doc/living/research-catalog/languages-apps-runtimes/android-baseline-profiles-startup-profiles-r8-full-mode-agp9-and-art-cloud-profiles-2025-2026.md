# Android Baseline Profiles, Startup Profiles, R8 Full Mode (AGP 9), and ART Cloud Profiles (2025–2026)

- **Category:** Languages, Apps & Runtimes (Android Runtime / ART, Build Toolchains, Performance Engineering)
- **Last Verified:** 2027-01-02
- **Primary Upstream Docs, Releases & Field Reports:**
  - Android Developers — [Baseline Profiles Overview](https://developer.android.com/topic/performance/baselineprofiles/overview) (`androidx.benchmark:benchmark-macro-junit4:1.5.0`, `androidx.profileinstaller:profileinstaller:1.4.1`, AGP 8.0+ / 9.0)
  - Android Developers Blog — [Leveling Guide for Your Performance Journey (2025-11-20)](https://android-developers.googleblog.com/2025/11/leveling-guide-for-your-performance.html)
  - Grab Production Case Study — [How Grab Cut ANRs by 32%: R8 Full Mode & Baseline Profiles (2026-11-02)](https://medium.com/@androidlab/how-grab-cut-anrs-by-32-an-r8-and-baseline-profiles-checklist-for-faster-app-startup-a596d37568a2)
  - Baseline Profiles Verification & Measurement Guide — [Droidly: Baseline Profiles in Android (2026-12-26)](https://droidly.io/articles/baseline-profiles)
  - AGP 9 + Gradle 9 R8 Defaults & Play Console Guidance — [Hiddify Android AGP 9 Migration Issue #2488 (2026-11-09)](https://github.com/hiddify/hiddify-app/issues/2488)

## Executive Summary

On Android, cold startup and early-frame jank are dominated by **ART (Android Runtime) execution mode**: newly installed or updated APKs initially run Dalvik bytecode (`.dex`) in interpreted or JIT modes, where startup methods that execute only once never reach the hotness threshold needed to trigger background JIT compilation. **Baseline Profiles** (`assets/dexopt/baseline.prof`), **Startup Profiles** (`startup-prof.txt`), and **R8 Full Mode** (now enforced by default alongside optimized resource shrinking in **AGP 9 / Gradle 9**, 2026) form the primary zero-rewrite optimization stack for Android apps.

- **Baseline Profiles** instruct ART at install time (API 28+ via Google Play, or API 24+ on first run via `androidx.profileinstaller:1.4.1`) to perform partial AOT compilation of hot startup and critical user journey (CUJ) methods before the user launches the app—bridging the gap before **ART Cloud Profiles** (API 31+) aggregate enough fleet telemetry for a new release.
- **Startup Profiles** (`includeInStartupProfile = true`) guide **R8 DEX layout optimization** (enabled by default from AGP 8.3+ when R8 minification is active) to pack startup classes into the primary `classes.dex` file, cutting page faults and class-loading I/O by an additional ~15–30% on top of Baseline Profiles alone.
- **AGP 9 + R8 Full Mode (2026):** Google Play Console actively flags legacy AGP 8 R8 configurations (`Your R8 configuration could be causing higher memory usage and lower performance`) and recommends AGP 9 (with built-in Kotlin and stricter R8 defaults such as `android.r8.strictFullModeForKeepRules` and optimized resource shrinking). In Grab's published production rollout, combining `proguard-android-optimize.txt` + Baseline/Startup Profiles yielded **~27% faster cold start** (12 points from R8, 15 from Baseline Profiles), **~25% fewer ANRs** (rising to 32% with full mode), and **16% smaller download size**.

## 1. How ART Compilation, Baseline Profiles, and Cloud Profiles Interact

ART executes `.dex` bytecode across three tiers:

1. **Interpreter:** Runs immediately with zero upfront compilation cost, but executes ~5–10x slower than native machine code. One-shot cold-start methods stay stuck here until background idle compilation runs (often hours or days later).
2. **JIT Compiler:** Tracks method invocation counts and compiles hot loops/methods in the background, helping long-lived sessions but doing nothing for first-frame cold start.
3. **Profile-Guided Partial AOT:** Uses human-readable profile rules (`baseline-prof.txt`) compiled into binary `assets/dexopt/baseline.prof` inside the APK/AAB. On install, ART AOT-compiles only the listed hot methods—avoiding the install-time bloat and storage cost of full-app AOT while making launch #1 perform like a warmed-up install.

### Baseline Profiles vs. Startup Profiles vs. Cloud Profiles

| Mechanism                                  | When It Runs                                                             | Primary Effect                                                                      | Key Limitation                                                                                                                                |
| ------------------------------------------ | ------------------------------------------------------------------------ | ----------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| **Baseline Profile (`baseline-prof.txt`)** | Install time (Play API 28+) or first launch (`profileinstaller` API 24+) | ART partial AOT compilation of startup + CUJ methods (scrolling, navigation, login) | Must be regenerated after major refactors/Compose upgrades to avoid staleness                                                                 |
| **Startup Profile (`startup-prof.txt`)**   | Build time (R8 DEX layout optimization, AGP 8.3+)                        | Packs startup classes into primary `classes.dex` to minimize page faults/DEX loads  | Requires `isMinifyEnabled = true` (R8); libraries cannot contribute Startup Profiles; benefit shrinks if startup code overflows `classes.dex` |
| **ART Cloud Profiles**                     | Post-rollout fleet aggregation via Google Play (API 31+)                 | Merges real-world device ART profiles for later installers                          | Unavailable for early adopters of every new release until enough devices run that exact version                                               |

Note that Jetpack libraries (including **Jetpack Compose**) ship their own library-level Baseline Profiles that AGP merges automatically into the app binary; app-authored profiles only need to cover app-specific journeys and entry points (launcher, notifications, deep links).

## 2. R8 Rule Rewriting, Full Mode & AGP 9 Shifts (2026)

### Unobfuscated Capture → Obfuscated Release Rewriting

Profile capture must run against an **unobfuscated** build so `baseline-prof.txt` records human-readable class/method descriptors (if `baseline-prof.txt` contains `La/b/c;`, capture ran on a minified build and will silently fail to match). During release builds, D8/R8 rewrites those unobfuscated rules onto the minified/obfuscated release symbols—increasing method coverage by ~30% and app performance by ~15% compared to raw unrewritten profiles.

### R8 Full Mode Breakage Checklist (Especially for JNI / UniFFI / Serialization)

Migrating from R8 compat mode to **R8 full mode** (and AGP 9's stricter defaults) delivers major shrinking/inlining gains (Grab reported 72% optimization, 73% shrinking, and 79.6% obfuscation in full mode), but breaks reflection-heavy patterns unless explicit `-keep` rules are audited:

- **Default Constructors Stripped:** Classes instantiated via `getDeclaredConstructor().newInstance()` require explicit `<init>()` keep rules.
- **Generic `Signature` Attributes Stripped:** Kept only on explicitly kept classes; breaks Gson `TypeToken` parsing (`IllegalStateException`).
- **Member Visibility Narrowing / Inlining:** R8 may change member visibility to inline aggressively, breaking reflection that expects a specific visibility.
- **Kotlin Reflection Metadata:** Requires keeping `RuntimeVisibleAnnotations` and `kotlin.Metadata`.
- **AGP 9 Built-in Kotlin Conflict:** AGP 9 builds Kotlin natively, clashing with legacy `org.jetbrains.kotlin.android` plugin applications in older Gradle/plugin setups; third-party plugins must support AGP 9 + Gradle 9 before upgrading.
- **Native FFI / JNI / Protobuf Boundaries:** Any Kotlin classes/methods called back from Rust (`uniffi` / `jni-rs`), C++, or Go native libraries—plus gRPC/Wire generated models—must be covered by targeted consumer ProGuard rules and smoke-tested on every ABI plus universal AAB builds.

## 3. Benchmarking, Verification & Common Pitfalls

The canonical toolchain pairs `androidx.benchmark:benchmark-macro-junit4:1.5.0`, `androidx.profileinstaller:profileinstaller:1.4.1`, and the `androidx.baselineprofile` Gradle plugin (`./gradlew :app:generateBaselineProfile`, requiring API 33+ or root on physical devices, or an AOSP Gradle Managed Device):

1. **Always Compare `CompilationMode.None()` vs. `CompilationMode.Partial()`** on a non-debuggable release-equivalent build (`isDebuggable = false`; debuggable builds disable JIT/AOT and skew timings 2–5x).
2. **Call `reportFullyDrawn()`:** Without it, `timeToFullDisplayMs` falls back to an early heuristic that understates real startup latency.
3. **Avoid Fake Cold Starts:** Explicitly call `pressHome()` and `killProcess()` in `setupBlock` when testing `StartupMode.COLD`, and run at least 5–10 iterations on a locked-clock physical device or rooted GMD.
4. **Verify Runtime Installation via `ProfileVerifier`:** Query `ProfileVerifier` at runtime in local/sideloaded builds (and ensure `androidx.profileinstaller` is linked in `:app`) so non-Play APKs actually install the profile.
5. **Do Not Over-Scope Profiles:** Profiling every screen exhausts ART's install-time compilation budget and overflows `classes.dex`. Restrict Startup Profiles strictly to initial display entry points (launcher, deep link, notification) and keep Baseline Profiles focused on startup + top 2–3 hot CUJs.
6. **Know What Profiles Cannot Fix:** Baseline Profiles eliminate interpretation/JIT overhead, not main-thread I/O, heavy `Application.onCreate()` initialization, or blocking network calls before the first frame.

## 4. Relevance to `developing-today/code` (Android Apps, `id`, Rust/UniFFI & Pure-Rust Packaging)

1. **Kotlin/Compose + Rust (`uniffi` / `jni`) Apps:** For Gradle-built Android apps in `developing-today/code` (Lane B), adding a `:baselineprofile` module (`androidx.baselineprofile` + `androidx.profileinstaller:1.4.1`) and enabling R8 full mode with Startup Profiles is the highest-ROI startup/ANR optimization on the JVM/Kotlin side. Pair every Rust/UniFFI JNI callback boundary with explicit consumer `-keep` rules and release-mode ABI smoke tests before flipping AGP 9 / R8 full mode.
2. **Pure-Rust APK Packaging (`rndk` / `cargo-rapk`) Trade-off:** Pure-Rust Android apps (`NativeActivity` / `GameActivity`) spend most execution time in native AOT-compiled ARM64 `.so` binaries rather than ART `.dex` bytecode—so Baseline Profiles yield minimal gain for pure-Rust game loops, though they still accelerate `GameActivity` / Jetpack wrapper glue if packaged via Gradle.
3. **Perfetto + Macrobenchmark Closed Loop:** Combine Macrobenchmark (`CompilationMode.None()` vs. `Partial()`) with **Perfetto** tracing (already cataloged) to separate ART bytecode interpretation cost from native Rust FFI / `Application.onCreate` / disk I/O bottlenecks before tuning keep rules.

## 5. Related Catalog Entries

- [Perfetto v59: Android/Linux Tracing, Rust SDK & PerfettoSQL (2026)](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
- [React Native 0.82–0.89: New Architecture, Hermes v1, AGP 9 & UniFFI vs. Compose, Flutter & Tauri](./react-native-082-to-089-2025-2026-new-architecture-only-hermes-v1-jsi-cpp-abi-agp9-swiftpm-and-uniffi-bindgen-react-native-031-vs-compose-flutter-and-tauri-for-id-2026.md)
- [rndk 0.2.5 & cargo-rapk vs. cargo-ndk 4.1.2 + Gradle: Pure-Rust Android APK Packaging Trade-offs](./rndk-025-and-cargo-rapk-vs-cargo-ndk-412-gradle-2025-2026-pure-rust-android-apk-packaging-tradeoffs-2026.md)
- [rust-mobile `android-activity` 0.6.0–0.6.2, `GameActivity` 4.4.0 & `jni` 0.22 Prefab/IME Gaps](./rust-mobile-android-activity-060-to-062-2024-2026-gameactivity-440-jni-022-prefab-glue-conflict-gametextinput-null-slice-ub-and-accesskit-gaps-for-id-and-roc-arcade-2026.md)
- [Starter: NDK r29, `cargo-ndk` 4.1.2 & 16 KB Page-Size Allocator Audit for `id` Android](./starter-ndk-r29-cargo-ndk-412-and-16kb-zram-allocator-audit-for-id-android-2026.md)
- [UniFFI 0.32 (`jni-parse-rs`) & Diplomat 0.17 Rust FFI (2026 Refresh)](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
