# Android R8 Full Mode, AGP 9.3+ `optimization {}` DSL, Baseline & Startup Profiles, DEX Layout Optimization, and JNI/Rust Startup Engineering (Dec 2026)

- **Category**: Languages, Apps & Runtimes
- **Lane**: Research Library Lane 3 (`languages-apps-runtimes`)
- **Last Researched**: 2026-12-30
- **Next Refresh**: 2027-06-30
- **Primary Targets**: `id` (Android), `Launchpad` (Android), `Roc` (Android/JNI hosts), `Fleet`
- **Upstream Docs & References**:
  - [Enable app optimization with R8 — Android Developers (Dec 21, 2026)](https://developer.android.com/topic/performance/app-optimization/enable-app-optimization)
  - [About keep rules — Android Developers (Dec 9, 2026)](https://developer.android.com/topic/performance/app-optimization/keep-rules-overview)
  - [Configuration of R8 (R8 Analyzer Reference) — Android Developers (Dec 17, 2026)](https://developer.android.com/agents/skills/performance/r8-analyzer/references/configuration) & [android/skills `CONFIGURATION.md`](https://github.com/android/skills/blob/main/performance/r8-analyzer/references/CONFIGURATION.md)
  - [Baseline Profiles Overview — Android Developers](https://developer.android.com/topic/performance/baselineprofiles/overview)
  - [Baseline Profiles in Android: Setup & Measurement — Droidly (Dec 26, 2026)](https://droidly.io/articles/baseline-profiles)
  - [How Grab Cut ANRs by 32%: R8 & Baseline Profiles Checklist (Nov 2, 2026)](https://medium.com/@androidlab/how-grab-cut-anrs-by-32-an-r8-and-baseline-profiles-checklist-for-faster-app-startup-a596d37568a2)
  - [Google Play's February 2027 Memory Rules — R8 & DEX Impact (Dec 23, 2026)](https://medium.com/@ravinnpawar/google-plays-february-2027-memory-rules-how-to-pass-them-4aa8113185dd)
- **Related Catalog Articles**:
  - [Android Jetpack Benchmark 1.4–1.6-alpha04, Baseline/Startup Profiles, ArtMetric & R8 Optimization](./android-jetpack-benchmark-14-to-16-alpha04-baseline-startup-profiles-artmetric-and-r8-optimization-2026.md)
  - [AGP 9.5–9.6 & Gradle 9.9.3–9.9.4 (Dec 2026): KGP 2.5.0 Split, KSP Decoupling & Memory Budgets](./agp-95-to-96-and-gradle-993-to-994-dec-2026-kgp-250-split-ksp-decoupling-on-device-coverage-markdown-reports-and-memory-budgets-for-id-android-2026.md)
  - [Android 17 ART Runtime Performance: Generational CMC, Time-Based GC & Memory Limiter](./android-17-art-runtime-performance-2026-generational-cmc-time-based-gc-deliqueue-lock-free-messagequeue-and-memory-limiter-anonswap-for-id-2026.md)
  - [Android 16 KB Page Size Enforcement (2025–2027) & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [`jni-rs` 0.22.0–0.22.5: `AttachGuard`, Pending-Exception UB, `bind_java_type!` & Android MUTF-8](./jni-rs-0220-to-0225-2026-attachguard-pending-exception-ub-bind-java-type-android-mutf8-and-vs-uniffi-diplomat-for-id-android-2026.md)
  - [UniFFI 0.32, `jni-parse-rs` & Diplomat 0.17 Rust FFI Refresh](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
  - [Compose Multiplatform 1.10–1.13 & Kotlin 2.2.20–2.5.0](./compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)

---

## 1. Executive Summary

By December 2026, Android's release-build optimization pipeline has converged around three tightly coupled layers: **R8 full-mode whole-program shrinking & optimized resource shrinking** (streamlined in **AGP 9.0–9.6**), **Startup Profiles driving R8 DEX layout optimization**, and **Baseline Profiles driving install-time ART AOT compilation** (`assets/dexopt/baseline.prof`). Together, these layers govern cold-start latency, ANR rates, APK/AAB download size, and resident DEX/ART memory ahead of **Google Play's February 2027 memory rules**.

While our sibling article on [Jetpack Benchmark 1.4–1.6-alpha04](./android-jetpack-benchmark-14-to-16-alpha04-baseline-startup-profiles-artmetric-and-r8-optimization-2026.md) covers `ArtMetric` and benchmark harness internals, this deep dive focuses on the **AGP 9.3+ `optimization {}` DSL & `.keep` source-set migration**, **R8 full-mode failure modes (especially across Rust/JNI/UniFFI boundaries)**, **R8 profile-rule rewriting + DEX layout packing mechanics**, and **production verification gates** (`ProfileVerifier`, Macrobenchmark `CompilationMode`, and keep-rule hygiene) for `id` and `Launchpad` Android builds.

---

## 2. AGP 9.0–9.6 R8 Configuration & DSL Evolution (2025–2026)

Android Gradle Plugin 9.x eliminated several long-standing footguns where apps shipped "minified" builds that silently disabled most R8 optimizations ([Enable app optimization with R8](https://developer.android.com/topic/performance/app-optimization/enable-app-optimization), Dec 21, 2026; [R8 Analyzer Configuration](https://developer.android.com/agents/skills/performance/r8-analyzer/references/configuration), Dec 17, 2026):

| Milestone            | Behavioral / DSL Change                                                                                                        | Operational Impact                                                                                                                                                                 |
| :------------------- | :----------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **AGP 8.12–8.13**    | `android.r8.optimizedResourceShrinking=true` opt-in property                                                                   | Unifies code and resource reference graphs so resources referenced _only_ by dead code are removed                                                                                 |
| **AGP 9.0**          | Removed legacy `proguard-android.txt`; **optimized resource shrinking enabled by default** whenever `isShrinkResources = true` | Eliminates the classic trap where `proguard-android.txt` kept `-dontoptimize` active in release builds                                                                             |
| **AGP 9.3+**         | Introduced single-block **`optimization { enable = true }`** DSL + **`src/<variant>/keepRules/*.keep`** source set             | Enables R8 code shrinking, resource shrinking, optimized resource shrinking, and `proguard-android-optimize.txt` (opt-out via `keepRules { includeDefault = false }`) in one block |
| **Default Mode**     | **R8 Full Mode** (`android.enableR8.fullMode=true`) active by default                                                          | Aggressive devirtualization, class merging, visibility widening, and strict reflection assumptions                                                                                 |
| **Keep Annotations** | **Jetpack Keep annotations (alpha)**                                                                                           | Allows declaring reflection sites directly in Kotlin/Java source to generate narrow, conditional keep rules instead of broad wildcard rules                                        |

### Canonical AGP 9.3+ Kotlin DSL (`build.gradle.kts`)

```kotlin
android {
    buildTypes {
        release {
            optimization {
                enable = true // Code + optimized resource shrinking + default Android optimize rules
            }
        }
    }
}
```

Custom keep rules are placed in `src/main/keepRules/custom-rules.keep` (or `src/<variant>/keepRules/*.keep`) rather than scattering `proguardFiles(...)` calls across build scripts ([About keep rules](https://developer.android.com/topic/performance/app-optimization/keep-rules-overview), Dec 9, 2026). Legacy `isMinifyEnabled = true` / `isShrinkResources = true` remains supported on AGP 9.3+ for backward compatibility, but Google's Dec 2026 R8 Analyzer explicitly treats `optimization { enable = true }` as the preferred canonical configuration.

---

## 3. Architecture: R8 Rule Rewriting, Startup Profiles & Baseline Profiles

A common misconception is that Baseline Profiles and Startup Profiles are redundant. They operate at **different pipeline stages** and compound multiplicatively ([Baseline Profiles Overview](https://developer.android.com/topic/performance/baselineprofiles/overview); [Droidly Dec 2026 guide](https://droidly.io/articles/baseline-profiles)):

| Mechanism                                       | Pipeline Stage                                                          | Input File                                            | Artifact / Effect                                                                                               | Reported Gain (Google / Case Studies)                                                   |
| :---------------------------------------------- | :---------------------------------------------------------------------- | :---------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------- |
| **R8 Full Mode + Optimized Resource Shrinking** | Build time (D8/R8)                                                      | `*.keep` + merged library rules                       | Shrinks, inlines, devirtualizes, obfuscates, and prunes dead code + resources jointly                           | Smaller DEX/APK; ~12 percentage points of cold-start reduction in Grab case study       |
| **Startup Profiles + DEX Layout Optimization**  | Build time (R8, enabled by default from AGP 8.3 when R8 is on)          | `startup-prof.txt` (`includeInStartupProfile = true`) | Packs startup-critical classes into primary **`classes.dex`** to avoid multi-DEX page faults on cold start      | **+15–30% faster startup** on top of Baseline Profiles (more on large multi-DEX apps)   |
| **R8 Profile Rule Rewriting**                   | Build time (D8/R8)                                                      | Unobfuscated `baseline-prof.txt` & `startup-prof.txt` | Maps human-readable class/method rules from an unminified capture build onto obfuscated/inlined release symbols | **~30% higher method coverage**, **~15% better app performance**                        |
| **Baseline Profiles**                           | Install time (Play API 28+ / `androidx.profileinstaller` 1.4.1 API 24+) | Binary `assets/dexopt/baseline.prof`                  | ART performs partial AOT (`speed-profile`) at install _before_ first launch and before Cloud Profiles aggregate | **~30% faster code execution** from first launch; eliminates day-1 JIT/interpreter jank |

### Critical Coupling Rules

1. **Capture Unobfuscated, Ship Obfuscated**: Profile capture _must_ run against an unminified, unobfuscated build (`baseline-prof.txt` must contain readable class names, never `La/b/c;`), while the release build _must_ run R8 with obfuscation and optimization enabled so R8 can rewrite rules and perform DEX layout optimization.
2. **Startup Profiles Are App-Only and Capacity-Bounded**: Libraries (such as Jetpack Compose) can ship Baseline Profiles that merge into the app, but **libraries cannot contribute Startup Profiles**. Keep `includeInStartupProfile = true` restricted strictly to launcher, notification, and deep-link cold-start paths; once startup code overflows primary `classes.dex`, DEX layout gains degrade sharply ([Nov 2026 checklist](https://medium.com/@androidlab/how-grab-cut-anrs-by-32-an-r8-and-baseline-profiles-checklist-for-faster-app-startup-a596d37568a2)).
3. **Cooperation with Play Cloud Profiles**: Baseline Profiles cover the cold-start window immediately after install or app update, before enough fleet telemetry accumulates for Google Play Cloud Profiles.

---

## 4. Benchmarks & Production Evidence

_Evidence classification_: Distinguish Google official documentation guidance from third-party production case studies.

- **Google Official Figures** ([Baseline Profiles Overview](https://developer.android.com/topic/performance/baselineprofiles/overview)):
  - Install-time Baseline Profiles: **~30% faster code execution** on first launch.
  - R8 profile rule rewriting: **~30% more methods covered** and **~15% higher app performance**.
  - Startup Profiles + DEX layout optimization: **+15% (up to 30% on large apps)** additional startup speed over Baseline Profiles alone.
- **Grab Production Case Study (Nov 2026, third-party reported)** ([AndroidLab / Grab breakdown](https://medium.com/@androidlab/how-grab-cut-anrs-by-32-an-r8-and-baseline-profiles-checklist-for-faster-app-startup-a596d37568a2)):
  - **Phase 1 (2025, `proguard-android-optimize.txt` + Baseline & Startup Profiles, R8 compat mode)**: ~25% fewer ANRs, **16% smaller download size**, **~27% faster cold start** (12 pts from R8 + 15 pts from Baseline/Startup Profiles).
  - **Phase 2 (R8 full mode + keep-rule pruning)**: Reached **72% optimization, 73% shrinking, and 79.6% obfuscation**, pushing total ANR reduction to **32%**.
- **Google Play February 2027 Memory Rules**: Apps with **under 10 MB of DEX** are exempt from the 25% memory rule ([Dec 2026 analysis](https://medium.com/@ravinnpawar/google-plays-february-2027-memory-rules-how-to-pass-them-4aa8113185dd)); aggressive R8 full-mode shrinking + Startup Profile DEX packing directly reduces both total DEX size and cold-start mmap page-fault footprint.

---

## 5. Failure Modes & R8 Full-Mode Gotchas (Especially for Rust / JNI / UniFFI Apps)

### 5.1 Standard R8 Full-Mode Breakages

Switching from compat mode (`android.enableR8.fullMode=false`) to default full mode commonly breaks reflection-heavy code:

1. **Stripped Default Constructors**: Classes instantiated via `getDeclaredConstructor().newInstance()` lose `<init>()` unless explicitly kept.
2. **Stripped Generic `Signature` Attributes**: Breaks Gson `TypeToken` deserialization (`IllegalStateException`) unless `Signature` is kept on explicitly kept model classes (prefer compile-time `kotlinx.serialization` over reflection-based Gson/Moshi).
3. **Visibility Widening & Inlining**: R8 may change `private` member visibility to inline aggressively, breaking reflection lookups that assert `private` modifiers.
4. **Kotlin Reflection**: Requires keeping `RuntimeVisibleAnnotations` and `kotlin.Metadata` on reflected types.
5. **Over-Broad Third-Party Consumer Rules**: A single transitive dependency shipping `-keep class ** { *; }` silently disables shrinking across large subgraphs. Inspect merged rules (`-printconfiguration`) and unused-rule reports in CI.

### 5.2 JNI, `jni-rs`, and UniFFI Boundary Pitfalls

In Rust-backed Android apps (`id`, `Launchpad`, `Roc` native hosts), R8 **cannot see into compiled native `.so` binaries** (`libid.so`, `libuniffi_*.so`):

- **Reverse JNI Calls (`FindClass` / `GetMethodID` / `GetFieldID`)**: If Rust calls back into a Kotlin/Java class, callback interface, or exception constructor via `jni-rs` (`bind_java_type!`) or UniFFI foreign-trait trampolines, R8 full mode will rename, inline, or delete that Kotlin target unless guarded with narrow `@Keep` / Jetpack Keep annotations or explicit `.keep` rules scoped to the exact FFI package.
- **Native-Method Signature Mismatch**: `external fun` declarations bind by mangled class+method name (`Java_pkg_Class_method`) unless registered dynamically via `JNI_OnLoad` + `RegisterNatives`. Renaming the declaring Kotlin class breaks static JNI symbol resolution at runtime (`UnsatisfiedLinkError`).
- **Startup Profile Blind Spot for Native Init**: Baseline/Startup Profiles only optimize ART bytecode (`.dex`), _not_ `System.loadLibrary()` ELF loading, 16 KB `PT_LOAD` page mapping, or Rust static initializers. Heavy synchronous `System.loadLibrary()` calls in `Application.onCreate()` will stall cold start even with a perfect Startup Profile; defer non-critical `.so` loading off the main thread or behind lazy initialization.

---

## 6. Verification & CI Gates

1. **Readable Profile Sanity Check**: Assert that generated `src/<variant>/generated/baselineProfiles/baseline-prof.txt` and `startup-prof.txt` contain unobfuscated package/class names (zero `La/b/c;` entries) and stay within a single `classes.dex` budget for startup rules.
2. **Macrobenchmark A/B Proof**: Run Jetpack Macrobenchmark on a physical device or AOSP Gradle Managed Device (API 33+ or rooted) comparing `CompilationMode.None()` vs. `CompilationMode.Partial(BaselineProfileMode.Require)` for cold start (`timeToInitialDisplayMs` / `timeToFullDisplayMs`) and frame-timing metrics.
3. **Runtime `ProfileVerifier` Telemetry**: Query `androidx.profileinstaller.ProfileVerifier.getCompilationStatusAsync()` in debug/canary builds (and release health checks) to confirm `RESULT_CODE_COMPILED_WITH_PROFILE` is actually active on-device rather than silently failing profile install.
4. **Regenerate on Every Release**: Profiles drift as Compose screens and FFI entry points refactor; wire profile generation into release-branch CI rather than treating `baseline-prof.txt` as a one-time commit.

---

## 7. Concrete Relevance & Actionable Ideas for `developing-today/code`

1. **Adopt AGP 9.3+ `optimization { enable = true }` + `src/main/keepRules/` for `id` & `Launchpad` Android**:
   - Standardize release build configs on `optimization { enable = true }` (guaranteed R8 full mode + optimized resource shrinking + default Android optimize rules) and migrate ad-hoc `proguard-rules.pro` files into `src/main/keepRules/` with CI checks forbidding broad wildcard `-keep` rules from transitive dependencies.
2. **Establish a Strict FFI/JNI Keep-Rule Contract (`jni-rs` / UniFFI / Diplomat)**:
   - Isolate all Rust-to-Kotlin callback trampolines, exception types, and `external fun` entry points into a dedicated `*.ffi` package (or annotate with Jetpack Keep annotations), paired with an automated release-APK smoke test that exercises every Rust<->Kotlin boundary _after_ R8 full-mode shrinking.
3. **Ship Both Baseline & Startup Profiles + `ProfileVerifier` Check**:
   - Keep `includeInStartupProfile = true` tightly scoped to the initial `id`/`Launchpad` screen and deep-link handlers so startup classes fit cleanly inside primary `classes.dex`, keeping total DEX well below Google Play's 10 MB threshold ahead of Feb 2027 memory rules.
4. **Defer Native `.so` Initialization Off Main-Thread `onCreate`**:
   - Pair Startup Profiles (which accelerate Compose + Kotlin startup) with lazy background `System.loadLibrary()` initialization for Rust/Iroh/OpenBLAS native libraries so `timeToInitialDisplayMs` is not blocked by ELF loading or native runtime bootstrapping.

---

## 8. Gaps & Open Questions for Next Refresh (2027-06-30)

- **Jetpack Keep Annotations Stabilization**: Track promotion of Jetpack Keep annotations from alpha to stable and verify Kotlin 2.5.0 / KSP compatibility for automatic reflection/JNI keep-rule generation.
- **AGP 9.6+ / R8 Unused-Rule CI Tooling**: Evaluate native Gradle tasks for failing CI when unused or overly broad third-party consumer keep rules enter the dependency graph.
- **Post-Feb 2027 Google Play Memory Enforcement**: Measure real-world ART RSS + DEX footprint deltas on Android 16/17 devices for `id` Android (Compose + Rust/UniFFI `.so` + Baseline/Startup Profiles).

## Living Roc Host ABI Cross-Reference

Android `id` clients embedding Rust/UniFFI hosts alongside Wasm and native Roc worlds under `pkgs/id/` interoperate with host platforms implementing the living Roc host ABI contracts audited at `c5f1aca4764c`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
