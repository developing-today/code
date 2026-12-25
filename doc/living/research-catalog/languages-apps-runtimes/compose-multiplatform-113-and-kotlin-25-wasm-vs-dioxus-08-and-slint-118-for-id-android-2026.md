# Compose Multiplatform `1.13` & Kotlin `2.5` Wasm vs. Dioxus `0.8` & Slint `1.18` for `id-android`

- **Slug**: `compose-multiplatform-113-and-kotlin-25-wasm-vs-dioxus-08-and-slint-118-for-id-android-2026`
- **Category**: `languages-apps-runtimes`
- **Lane**: Lane 3 — Languages, Apps & Runtimes
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Compose Multiplatform `1.8`–`1.13.0` & Kotlin `2.2.20`–`2.5.0` Deep Dive](./compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)
  - [Dioxus `0.7`–`0.8` Alpha](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
  - [Slint `1.16`–`1.18`](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
  - [Gradle `9.0`–`9.9.2` & AGP `9.0`–`9.4.1`](./gradle-90-to-992-and-agp-90-to-941-configuration-cache-isolated-projects-kotlin-dsl-incremental-and-security-advisories-2026.md)

## 1. Executive Summary & Epistemic Classification

December 2026 marks a decisive maturation point across all three UI stacks competing for `id-android` and cross-platform companion shells: **Compose Multiplatform `1.13.0`** (Dec 1, 2026) + **Kotlin `2.5.0`** graduated Kotlin/Wasm to Stable, shrank `skiko.wasm` (`8.6 MB → 7.4 MB`), added desktop AppCDS/AOT startup (`2.1×–4.8×` faster) and WebGL interop, and paired with **Navigation 3 (`1.2.0`)** and **Material 3 (`1.5.0`)** ([Compose Multiplatform `1.13.0` Docs](https://kotlinlang.org/docs/multiplatform/whats-new-compose-113.html), [JetBrains Blog](https://blog.jetbrains.com/kotlin/2026/12/compose-multiplatform-1-13-0/)). Meanwhile, **Dioxus `0.8.0-alpha.4`** decoupled `dioxus-core`, upgraded `Blitz` to `0.3.0-beta.6`, and built **Android 16 KB ELF page alignment** directly into `dx` (`#6051`) ([Dioxus Releases](https://github.com/dioxuslabs/dioxus/releases)), while **Slint `1.18.1`** (Sep 21, 2026) added **`WGPU 30`**, experimental **`Vello`**, browser-delegated Wasm image decoding, and Android 14+ cutout/back-key fixes ([Slint on Lib.rs](https://lib.rs/crates/slint)). For **`id-android`**, the optimal architecture remains **decoupled**: keep the Rust core behind a thin UniFFI/JNI boundary, use **Compose Multiplatform `1.13` + Navigation 3** for mobile/Android/iOS shells where native IME, autofill, accessibility, and foldable adaptive layouts are table stakes, and reserve **Dioxus `0.8` (`Subsecond`)** and **Slint `1.18` (`WGPU`/`LinuxKMS`)** for pure-Rust desktop, arcade cabinet, and embedded shells.

| Epistemic Tier | Statements Grounded in This Review |
| :------------- | :--------------------------------- |
| **Verified Facts** | Compose Multiplatform `1.13.0` (Dec 1, 2026; docs updated Dec 22, 2026) requires Android `minSdk 24`, `compileSdk 37.1`, Kotlin `2.4.0+` for Native and `2.4.20+` for JS/Wasm; ships `org.jetbrains.androidx.navigation3:navigation3-*:1.2.0`, Material3 `1.5.0`, stable `ComposeUIView`/`ComposeViewport`/web `preload`, `WebGLRenderTarget`, `enableBrowserWindowInsets`, `skiko.wasm` reduced from `8.6 MB` to `7.4 MB`, `stripJreFonts = true`, unbundled `Skottie`, and deprecated `compose.desktop.currentOs` ([Compose Multiplatform `1.13.0` Docs](https://kotlinlang.org/docs/multiplatform/whats-new-compose-113.html)). Dioxus `0.8.0-alpha.4` splits `dioxus-core` from `dioxus-vdom` (`#6021`/`#6024`), links Android `.so` libraries with 16 KB page alignment (`#6051`), upgrades Native to `Blitz 0.3.0-beta.6` (`#6153`), adds pointer capture (`#6121`) and `onresize` (`#6152`), and speeds up `asset!()` const eval `~13×` (`#6111`) ([Dioxus Releases](https://github.com/dioxuslabs/dioxus/releases)). Slint `1.18.1` shipped Sep 21, 2026 with `i-slint-backend-android-activity`, `WGPU`, and experimental `Vello` ([Slint on Lib.rs](https://lib.rs/crates/slint)). |
| **Vendor / Ecosystem Claims** | JetBrains benchmarks on a small demo app report `AotPrebuild` cutting desktop cold start from `2017 ms → 424 ms` (`4.8×`) on macOS M1 Ultra and `1356 ms → 650 ms` (`2.1×`) on Windows Dell Precision 5690 (JBR 25 recommended) ([Compose Multiplatform `1.13.0` Docs](https://kotlinlang.org/docs/multiplatform/whats-new-compose-113.html)). Dioxus `0.8` roadmap targets Swift/Kotlin/Java FFI, native widget embedding, and standalone `dx` ([Dioxus `0.8` Roadmap `#5024`](https://github.com/DioxusLabs/dioxus/discussions/5024)). |
| **Speculation & Open Questions** | Exact `id-android` cold-start JNI/UniFFI latency under Gradle `9.3+` + Kotlin `2.5.0` + R8 full mode vs. a pure-Rust Dioxus `0.8` / Slint `1.18` Android APK remains unbenchmarked in this repository. Whether Dioxus `Blitz` reaches full accessibility/IME parity for rich document editing in `0.8` GA is uncertain. |

## 2. Architecture, Rendering & State-Model Comparison

| Dimension | Compose Multiplatform `1.13.0` + Kotlin `2.5.0` | Dioxus `0.8.0-alpha.4` (`Subsecond` + `Blitz`/WebView) | Slint `1.18.1` (`WGPU 30` / `Vello` / Software) |
| :-------- | :---------------------------------------------- | :----------------------------------------------------- | :---------------------------------------------- |
| **Language & Build** | Kotlin + Gradle (`9.x`, AGP `9.x`, `compileSdk 37.1`, `minSdk 24`); Rust core via UniFFI/JNI | 100% Rust (`cargo` + `dx` CLI); zero JVM/Gradle for core UI (Gradle only for Android APK wrapper) | `.slint` compiled DSL + Rust/C++/Python/JS; zero WebView, runs down to `no_std` MCUs & `LinuxKMS` |
| **Renderer** | Skia (`Skiko`); `WebGLRenderTarget` interop on web; Metal/DirectX synchronous live resize | WebView (`wry`) or GPU-native `Blitz 0.3.0-beta.6` (WGPU HTML/CSS) | `FemtoVG` (`WGPU 30` / WebGPU+WebGL), `Skia`, experimental `Vello`, or `no_std` Software |
| **Hot Reload / Dev Loop** | Bundled Compose Hot Reload + Android Studio Previews | **`Subsecond`** live Rust binary hot-patching (framework-agnostic; also works in Bevy/Iced/Ratatui) | Live `.slint` previewer + fast incremental Rust callbacks |
| **Navigation & Adaptive State** | **Navigation 3 (`1.2.0`)**: team-owned `SnapshotStateList` back stack for foldable/tablet multi-pane scenes | Declarative typed router (`#[derive(Routable)]`) + `WASM-Split` lazy chunks | Component-driven state bindings; manual multi-pane orchestration |
| **Wasm Footprint** | Heavy (`skiko.wasm` **`7.4 MB`** after 1.13 shrink, down from `8.6 MB`) | Small (`~50 KB` hello-world claimed) + `WASM-Split` route chunking | Reduced in `1.18` via browser-delegated image decoders & subsetted fallback font |
| **Android 16 KB & Mobile Polish** | Native AndroidX IME, TalkBack, autofill, password prompts, edge-to-edge insets; requires NDK r28 16 KB alignment on Rust `.so` | Built-in **16 KB ELF alignment** (`#6051`); `Blitz` IME/a11y/native-widget FFI still maturing (`#5024`) | Android 14+ `Key.Back`, cutout insets, keyboard selection fixes; smaller native widget catalog |
| **Licensing** | Apache-2.0 | MIT / Apache-2.0 | Dual GPLv3 / Royalty-Free Desktop-Mobile-Web / Commercial Embedded |

## 3. Trade-Offs, Failure Modes & Operational Pitfalls

1. **Compose `1.13.0` Migration Breakages**: Upgrading to `1.13.0` removes `compose.web.targets(...)`, deprecates `compose.desktop.currentOs` (requiring explicit `org.jetbrains.compose.ui:ui:1.13.0` modules), unbundles `Skottie`, bumps Android to `minSdk 24` / `compileSdk 37.1`, and introduces a known partial-support caveat for iOS password autofill (full fix deferred to `1.13.1`) ([Compose Multiplatform `1.13.0` Docs](https://kotlinlang.org/docs/multiplatform/whats-new-compose-113.html)).
2. **Compose Web Bundle Weight vs. Browser-Native DOM**: Even after shrinking `skiko.wasm` to `7.4 MB`, Canvas/Skia web rendering carries a multi-megabyte cold download and non-native DOM text selection/SEO—making it ill-suited for `id`'s primary ProseMirror web editor compared to native DOM/Wasm.
3. **Dioxus `0.8` Alpha Churn & `Blitz` Gaps**: `0.8.0-alpha.4` still carries breaking changes (`keyboard-types 0.8`, `dioxus::launch` installing `ring` as global `rustls` provider `#5935`, `manganis::android::with_activity` returning `None` `#5936`), and `Blitz` cannot yet replace native Android widgets or rich web editors ([Dioxus Releases](https://github.com/dioxuslabs/dioxus/releases)).
4. **Slint Commercial Embedded Clause & Rich-Text Limits**: Slint's Royalty-Free license covers desktop/mobile/web, but closed-source embedded/MCU products require a commercial license, and `StyledText`/`@markdown` is not a full rich-text editor.

## 4. Benchmarks, Performance & Cross-Platform Implications

- **Desktop Startup**: Compose `1.13.0` `AotPrebuild` closes much of the historical JVM desktop cold-start penalty (`424 ms` macOS M1 Ultra, `650 ms` Windows), though pure-Rust Dioxus/Slint binaries still launch faster with smaller RSS and zero JBR runtime bundling.
- **Android 16 KB & JNI Overhead**: All three stacks can satisfy Google Play's 16 KB page-size mandate (`dx` `#6051` automates it for Dioxus; Compose + UniFFI requires NDK r28+ linker flags on Rust `.so` artifacts). The remaining unmeasured bottleneck for `id-android` is UniFFI/JNI marshalling overhead under R8 full mode during cold start and rapid scroll/sync updates.
- **Wasm32**: Kotlin `2.5.0` stable Wasm + Compose `1.13` `WebGLRenderTarget` unlock shared Kotlin UI+WebGL experiences, whereas Dioxus `WASM-Split` and Slint `1.18` browser decoders win wherever initial download size (`<1 MB`) matters.

## 5. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (`id-android`)**: Keep `id`'s Rust sync/crypto core strictly decoupled behind UniFFI/JNI. Adopt **Compose Multiplatform `1.13` + Navigation 3 (`1.2.0`) + Material 3 (`1.5.0`)** for `id-android` (and future iOS parity) to get first-class IME, accessibility, foldable multi-pane back stacks, and Compose Hot Reload, while keeping `id`'s web editor on native DOM/ProseMirror rather than `7.4 MB` `skiko.wasm`.
- **Roc**: Use **Slint `1.18`** (`FemtoVGWGPURenderer` + `LinuxKMS`) for ROC Arcade cabinet frontends and WGPU HUD overlays without X11/Wayland/WebView overhead, and evaluate Dioxus's framework-agnostic **`Subsecond`** hot-patching to accelerate Rust host development loops.
- **Launchpad**: Keep Launchpad's local developer control plane lightweight in Rust (Dioxus/Tauri or Slint) rather than shipping a bundled JBR, while testing Compose `1.13` `AotPrebuild` only if Launchpad ever shares UI code directly with `id-android`.
- **Super**: Add an `id-android` cold-start & JNI-marshalling benchmark (Gradle `9.3+` + Kotlin `2.5.0` + R8 full mode) alongside APK/AAB size and 16 KB ELF alignment checks in Super's mobile CI matrix.
- **Fleet**: For headless homelab/edge rack displays and appliance status kiosks managed by `fleet`, **Slint `1.18` (`LinuxKMS` / `Vello`)** delivers zero-display-server GPU UI in a single static Rust binary.

## 6. Primary Citations

- [Kotlin Docs — What's New in Compose Multiplatform `1.13.0` (Dec 22, 2026: `skiko.wasm`, `AotPrebuild` benchmarks, `WebGLRenderTarget`, `Navigation3 1.2.0`, migration notes)](https://kotlinlang.org/docs/multiplatform/whats-new-compose-113.html)
- [JetBrains Blog — Compose Multiplatform `1.13.0` Released (Dec 1, 2026)](https://blog.jetbrains.com/kotlin/2026/12/compose-multiplatform-1-13-0/)
- [`DioxusLabs/dioxus` Releases (`0.8.0-alpha.4`: `dioxus-core` facade, `Blitz 0.3.0-beta.6`, Android 16 KB `#6051`, `13×` `asset!()` speedup)](https://github.com/dioxuslabs/dioxus/releases)
- [`DioxusLabs/dioxus` Discussion #5024 — Dioxus `0.8` Roadmap](https://github.com/DioxusLabs/dioxus/discussions/5024)
- [Slint (`1.18.1`, Sep 21, 2026) — Rust GUI Library on Lib.rs](https://lib.rs/crates/slint)
