# `android-activity` `0.6.0` → `0.6.2` (2024–Dec 2026): `GameActivity 4.4.0`, `jni 0.22`, Prefab Glue Collisions, `GameTextInput` Null-Slice UB, & `eframe`/`accesskit` Gaps for `id` & ROC Arcade

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`#20785`)
- **Primary Upstream**: [`rust-mobile/android-activity`](https://github.com/rust-mobile/android-activity) ([crates.io](https://crates.io/crates/android-activity), [docs.rs](https://docs.rs/android-activity), [source `lib.rs`](https://docs.rs/crate/android-activity/latest/source/src/lib.rs), [Issue `#210`](https://github.com/rust-mobile/android-activity/issues/210))
- **Sibling Context**: Complements [`winit-031-beta5-dec-2026-modular-workspace-split-dyn-window-user-wake-up-unified-pointer-events-android-activity-ime-gaps-and-wingy-fork-for-id-and-roc-arcade-2026.md`](./winit-031-beta5-dec-2026-modular-workspace-split-dyn-window-user-wake-up-unified-pointer-events-android-activity-ime-gaps-and-wingy-fork-for-id-and-roc-arcade-2026.md) by examining the underlying Android glue layer itself.
- **Status**: Living research note (producer-complete, statically audited).

---

## 1. Executive Summary

`android-activity` is the de facto Rust native glue layer for Android apps (replacing the retired `ndk-glue` crate), bridging Android's Java/Kotlin `Activity` lifecycle into a Rust `#[no_mangle] fn android_main(app: AndroidApp)` entry point. After nearly two years on `0.6.0` (Apr 26, 2024, pinned to AGDK `GameActivity 2.0.2`), the crate shipped two notable 2026 updates:

- **`0.6.1` (Mar 24, 2026)**: Upgraded to **Jetpack `androidx.games:games-activity:4.4.0`** (backwards compatible with `4.0.0`) and adopted **`jni 0.22`** ([Issue `#210`](https://github.com/rust-mobile/android-activity/issues/210)).
- **`0.6.2` (Dec 18, 2026)**: Latest `0.6.x` maintenance release on [docs.rs](https://docs.rs/android-activity), exposing window insets (`SystemBars`, `SystemGestures`, `TappableElement`, `Rect`), `AndroidAppWaker`, lifecycle commands (`Start`, `ConfigChanged`, `LowMemory`), and `run_on_java_main_thread`-style closure dispatch ([`src/lib.rs`](https://docs.rs/crate/android-activity/latest/source/src/lib.rs)).

For **`id`**, **ROC Arcade**, and any Rust-on-Android UI stack (`winit`, `eframe`/`egui`, `ruffle-android`, `DrawnUi`), the crate's design trade-offs and 2026 field reports expose concrete ABI, UB, and integration hazards that must be engineered around explicitly.

---

## 2. Architecture: `NativeActivity` vs. `GameActivity` & Mutual Exclusion

Android's application model is fundamentally a JVM running Java/Kotlin code that loads a native `cdylib` (`.so`)—never the reverse. `android-activity` abstracts two mutually exclusive `Activity` base classes (enforced by a compile-time error if both features are enabled or neither is selected; [`src/lib.rs`](https://docs.rs/crate/android-activity/latest/source/src/lib.rs)):

| Dimension                        | `native-activity` (`NativeActivity`)                             | `game-activity` (`androidx.games:games-activity:4.4.0`)                                                    |
| :------------------------------- | :--------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------- |
| **Java / Gradle Build Required** | No (built into Android OS)                                       | Yes (`androidx.games:games-activity:4.4.0` Gradle dep)                                                     |
| **Base Class**                   | `android.app.NativeActivity`                                     | `AppCompatActivity` (Jetpack / AndroidX)                                                                   |
| **IME / On-Screen Keyboard**     | No built-in IME (physical/basic ASCII key events only)           | Built-in `GameTextInput` IME support                                                                       |
| **Prefab Integration Hazard**    | N/A                                                              | **Must NOT enable native Prefab support** (upstream C++ glue collides with `android-activity`'s Rust glue) |
| **Best Fit**                     | Minimal prototypes, headless/canvas apps without rich text input | Production apps needing IME, AndroidX compatibility, modern window insets                                  |

### Key Architectural Contracts

- **Single-Glue Constraint**: Two glue crates (e.g., `ndk-glue` and `android-activity`) cannot coexist in one dependency graph. Middleware crates (Bluetooth, Camera, Audio) **must not** depend on `android-activity`; they should depend on `ndk-context` instead so they remain compatible with any host app or embedded `.so`.
- **`android_on_create` Hook**: Optional callback invoked on the Java main/UI thread _inside_ `Activity.onCreate()` _before_ `android_main()` spawns its native thread—required for Android SDK APIs (`android.view.View`, etc.) restricted to the UI thread.
- **MSRV & Versioning Policy**: Targets the last three stable Rust releases (~3 months); MSRV bumps are explicitly treated as non-semver-breaking patch changes unless public API changes. `jbindgen` is used to generate JNI bindings for the test app.

---

## 3. Release Timeline (`0.5.0` → `0.6.2`)

| Version           | Release Date        | Notable Shifts                                                                                                                                       |
| :---------------- | :------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0.5.0` – `0.5.2` | Oct 2023 – Jan 2024 | Initial `ndk-glue` replacement rollout across `winit 0.28+`                                                                                          |
| `0.6.0`           | Apr 26, 2024        | Pinned to AGDK `GameActivity 2.0.2` ([crates.io `0.6.0`](https://crates.io/crates/android-activity/0.6.0))                                           |
| `0.6.1`           | Mar 24, 2026        | Upgraded to `GameActivity 4.4.0` (compatible with `4.0.0`) + `jni 0.22` ([Issue `#210`](https://github.com/rust-mobile/android-activity/issues/210)) |
| `0.6.2`           | Dec 18, 2026        | Maintenance release over `0.6.1` / `GameActivity 4.4.0` ([docs.rs](https://docs.rs/android-activity))                                                |

---

## 4. Real-World 2026 Failure Modes & Production Field Reports

1. **`GameTextInput` Null-Pointer Slice UB (`0.6.1`)**: Downstream Rust + Skia Android engine [`DrawnUi.Rust`](https://github.com/DrawnUi/DrawnUi.Rust/blob/main/solved-android.md) documented that `android-activity 0.6.1` can slice a null pointer when `text_input_state()` is queried before `GameTextInput` has initialized its state—triggering immediate undefined behavior / panic if called early during activity startup.
2. **Prefab C++ Glue Collision (`game-activity`)**: Following Google's standard AGDK instructions to enable native Prefab support compiles and links upstream C++ `GameActivity` glue, which clashes directly with `android-activity`'s own Rust glue layer ([upstream README](https://github.com/rust-mobile/android-activity)).
3. **`eframe` `accesskit` Mutual Exclusion (`native-activity`)**: [`CraftApps-Android/PATCHES.md`](https://github.com/areilly111/CraftApps-Android/blob/main/PATCHES.md) documents that in `eframe 0.36`, enabling `accesskit` (default) alongside `android-native-activity` triggers a hard compile error, forcing Android ports to strip `accesskit` from shared UI crates—creating an accessibility regression trade-off for pure-Rust Android UIs.
4. **Stylus & Proprietary `MotionEvent` Loss**: Under `NativeActivity`, raw Java `MotionEvent` fields are invisible to app code. `CraftApps-Android` had to vendor and patch `android-activity 0.6.1` to remap Samsung S Pen side-button proprietary actions (`211`/`213`/`212`/`214`) back to down/move/up/cancel and preserve stylus button/tool metadata dropped by `winit`.
5. **Real-World `jni 0.22` Migration Friction**: Ecosystem PRs (e.g., [`ruffle-rs/ruffle-android` #1440](https://github.com/ruffle-rs/ruffle-android/actions/runs/23784976199)) illustrate that upgrading `android-activity 0.6.1` + `jni 0.22.4` + `GameActivity 4.4.0` simultaneously can require non-trivial dependency lockstep across downstream JNI crates.

---

## 5. Comparative Context & Sibling Docs

- **Windowing Layer (`winit 0.31-beta.5`)**: See [`winit-031-beta5-dec-2026-modular-workspace-split-dyn-window-user-wake-up-unified-pointer-events-android-activity-ime-gaps-and-wingy-fork-for-id-and-roc-arcade-2026.md`](./winit-031-beta5-dec-2026-modular-workspace-split-dyn-window-user-wake-up-unified-pointer-events-android-activity-ime-gaps-and-wingy-fork-for-id-and-roc-arcade-2026.md) for how `winit` consumes `android-activity` and inherits its IME/lifecycle gaps.
- **Android 16 KB Page-Size & NDK Alignment**: Pair `android-activity` `.so` packaging with [`android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md`](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md), [`android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md`](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md), and [`android-17-art-16kb-page-size-and-rust-jni-abi-2026.md`](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md).
- **Alternative Pure-Rust Android UI Stacks**: Contrast `android-activity` + `winit`/`eframe` against [`dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md`](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md) and [`linebender-xilem-masonry-040-and-makepad-10-to-20-project-robius-2025-2026-pure-rust-cross-platform-ui-architectures-for-android-wasm-and-desktop-vs-slint-dioxus-and-compose-for-id-2026.md`](./linebender-xilem-masonry-040-and-makepad-10-to-20-project-robius-2025-2026-pure-rust-cross-platform-ui-architectures-for-android-wasm-and-desktop-vs-slint-dioxus-and-compose-for-id-2026.md).

---

## 6. Actionable Lessons for `id`, ROC Arcade, & `developing-today/code`

1. **Standardize on `game-activity` (`4.4.0`) Without Prefab for User-Facing Apps**: Reserve `native-activity` strictly for headless/gamepad-only arcade demos. For **`id`**, require `game-activity` (`androidx.games:games-activity:4.4.0`), explicitly disable AGDK Prefab in Gradle CI checks, and keep `android-activity` strictly in the app binary crate (never in shared middleware libraries—use `ndk-context` instead).
2. **Guard Early `text_input_state()` Calls & Test Startup Sequencing**: Add a regression check verifying no `text_input_state()` call executes before IME/focus initialization completes, avoiding the `0.6.1` null-pointer slice UB reported by `DrawnUi.Rust`.
3. **Plan an Explicit Accessibility Path**: Because `eframe`/`accesskit` collides with `android-native-activity`, document whether Android builds use a thin Kotlin/Compose shell hosting native `wgpu`/Roc surfaces (preserving TalkBack, predictive back, and stylus `MotionEvent` metadata) rather than forcing pure `NativeActivity`.
4. **Keep `jni` & `android-activity` Upgraded Together in Lockstep**: Pin `android-activity 0.6.2` + `jni 0.22.x` + `GameActivity 4.4.0` in a single atomic dependency update alongside the 16 KB ELF alignment CI gate.

---

## 7. Primary Sources

- `rust-mobile/android-activity` Repository: <https://github.com/rust-mobile/android-activity>
- Crates.io (`android-activity` latest & `0.6.0`): <https://crates.io/crates/android-activity> | <https://crates.io/crates/android-activity/0.6.0>
- Docs.rs (`android-activity` `0.6.2` & `src/lib.rs`): <https://docs.rs/android-activity> | <https://docs.rs/crate/android-activity/latest/source/src/lib.rs>
- AGDK `GameActivity 4.4.0` / `jni 0.22` Upgrade Issue (`#210`): <https://github.com/rust-mobile/android-activity/issues/210>
- `DrawnUi.Rust` Android Notes (`0.6.1` null-pointer slice UB): <https://github.com/DrawnUi/DrawnUi.Rust/blob/main/solved-android.md>
- `CraftApps-Android` `PATCHES.md` (`accesskit` conflict & S Pen `MotionEvent` patch): <https://github.com/areilly111/CraftApps-Android/blob/main/PATCHES.md>
- `ruffle-rs/ruffle-android` `0.6.1` / `jni 0.22.4` PR run: <https://github.com/ruffle-rs/ruffle-android/actions/runs/23784976199>
