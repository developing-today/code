# Flutter 3.35–3.50 & Dart 3.10–3.14 (2025–2026): Impeller on Android & Desktop, Stable Build Hooks (`package_ffi`), WasmGC Across Browsers, Hybrid Composition++ & `flutter_rust_bridge` vs. Compose Multiplatform, Dioxus 0.8 & Slint 1.18 for `id`

- **Category:** Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status:** Living Research Entry (verified December 2026)
- **Tracking:** `Refs #20785`
- **Target Systems:** `id` (Android, desktop & web client architecture with Rust core via FFI), `launchpad` (cross-platform web/mobile companion apps)
- **Latest Verified Releases:** Flutter **3.35** (Aug 2025), **3.38 / Dart 3.10** (Nov 12, 2025), **3.41 / Dart 3.11** (Feb 2026), **3.44 / Dart 3.12** (May 2026), **3.47** (Aug 12, 2026), and **3.50 / Dart 3.14** (Nov 11, 2026)

## 1. Executive Summary

Across six quarterly releases from August 2025 through November 2026 (**Flutter 3.35 -> 3.50**, **Dart 3.10 -> 3.14**), Flutter resolved its three longest-standing production friction points—shader-compilation jank, C/Rust FFI build boilerplate, and coupled SDK UI packages—while expanding WebAssembly (WasmGC) to Safari and Firefox:

1. **Impeller Completed Across Mobile & Desktop:** Impeller became mandatory on iOS (3.29+, no Skia fallback), default on Android API 29+ via Vulkan (3.38 deprecated the manual opt-out with a runtime warning), and **default on macOS, Windows, and Linux in Flutter 3.47 (Aug 2026)** with Signed Distance Function (SDF) text and vector rendering ([Flutter 3.47](https://flutter.dev/blog/whats-new-in-flutter-3-47), [Flutter 2026 Production Guide](https://blog.redlinesoft.net/posts/flutter-whats-new-production-apps-2026/)).
2. **Stable Dart Build Hooks (`hook/build.dart`) & `package_ffi`:** Stabilized in **Dart 3.10 (Nov 2025)**, build hooks (formerly Native Assets) let Dart/Flutter packages compile or fetch native C, C++, Rust, or Swift dynamic libraries directly without maintaining separate CMake, Gradle, and SwiftPM plugin templates ([Dart 3.10](https://dart.dev/blog/announcing-dart-3-10)). **Flutter 3.44** deprecated `plugin_ffi` in favor of `flutter create --template=package_ffi`.
3. **Android Modernization (Hybrid Composition++, AGP 9 & Built-in Kotlin):** Flutter 3.35 raised Android min SDK to API 24 and deprecated 32-bit x86; **Flutter 3.44** shipped **Hybrid Composition++ (HCPP)** for platform views (requiring Android 14 / API 34+ and Impeller Vulkan, enabled by default on beta in `3.49.0-0.1.pre`); **Flutter 3.50** added **Built-in Kotlin for plugins** (manual KGP application will fail under AGP 10) and AGP 9 new DSL support ([Flutter 3.44](https://flutter.dev/blog/whats-new-in-flutter-3-44), [Flutter 3.50](https://flutter.dev/blog/whats-new-in-flutter-3-50)).
4. **WasmGC Web & Decoupled Design Systems:** Flutter 3.35 stabilized web stateful hot reload and added Wasm dry-runs; **Flutter 3.50 (Nov 2026)** brought **WebAssembly support to Safari and Firefox** alongside built-in web content hashing and a native browser text layout preview. Meanwhile, **Flutter 3.47** launched standalone `material_ui` and `cupertino_ui` 1.0 packages, and **Flutter 3.50** formally deprecated the coupled `package:flutter/material.dart` and `package:flutter/cupertino.dart` libraries ([Flutter 3.47](https://flutter.dev/blog/whats-new-in-flutter-3-47), [Flutter 3.50](https://flutter.dev/blog/whats-new-in-flutter-3-50)).
5. **CocoaPods Sunset (Dec 2026):** With CocoaPods trunk becoming read-only in **December 2026**, **Swift Package Manager** became default in Flutter 3.44 and disabling it triggers warnings on every CLI invocation in Flutter 3.50 ([Flutter 3.50](https://flutter.dev/blog/whats-new-in-flutter-3-50)).

## 2. Architecture & Release Progression (2025–2026)

### 2.1 Impeller Rendering Engine & Android Hybrid Composition++

- **Ahead-of-time shader pipeline:** Impeller eliminates Skia's runtime shader-compilation jank by shipping a fixed library of build-time compiled shaders over Metal (Apple) and Vulkan (Android, desktop), with automatic OpenGL ES fallback on non-Vulkan Android hardware. SkSL-era warm-up flags (`--cache-sksl`) are obsolete ([Production Guide](https://blog.redlinesoft.net/posts/flutter-whats-new-production-apps-2026/)).
- **2026 graphics milestones:** Flutter 3.44 improved Vulkan cache memory management, dropped-frame GPU/CPU sync, SDF circle math, and added `FragmentShader` get-uniform-by-name binding ([Flutter 3.44](https://flutter.dev/blog/whats-new-in-flutter-3-44)). Flutter 3.47 promoted Impeller to default on macOS, Windows, and Linux with SDF text rendering for lower-DPI desktop screens ([Flutter 3.47](https://flutter.dev/blog/whats-new-in-flutter-3-47)).
- **Hybrid Composition++ (HCPP):** Available since Flutter 3.44 stable (beta default in `3.49.0-0.1.pre`), HCPP improves embedded Android PlatformView performance and synchronization when running on **Android 14 (API 34+) + Impeller Vulkan**, falling back cleanly on older devices ([Flutter 3.50](https://flutter.dev/blog/whats-new-in-flutter-3-50)).

### 2.2 Dart 3.10–3.14, Stable Build Hooks & Rust FFI (`flutter_rust_bridge`)

- **Language & tooling shifts:** Dart 3.10 stabilized **dot shorthands** (`.start`), **Analyzer plugins**, and **Build hooks** ([Dart 3.10](https://dart.dev/blog/announcing-dart-3-10)). Dart 3.12 (May 2026) added **private named parameters**, experimental **primary constructors**, and native **Git LFS** support in `dart pub` ([Dart 3.12](https://dart.dev/blog/announcing-dart-3-12)). General-purpose Dart macros were paused in January 2025 in favor of augmentations ([Production Guide](https://blog.redlinesoft.net/posts/flutter-whats-new-production-apps-2026/)).
- **Native FFI & `flutter_rust_bridge`:**
  - **Build hooks (`hook/build.dart`)** standardize compiling/bundling `.so`/`.dylib`/`.dll` native code assets directly inside Dart packages without per-platform plugin wrappers (`package_ffi` replaces deprecated `plugin_ffi`).
  - For Rust cores (such as `id`'s Iroh/CRDT/crypto stack), **`flutter_rust_bridge`** generates safe async/streaming Dart bindings over `dart:ffi` running off the UI thread, adding minimal call overhead (~200ns vs. ~100ns raw FFI, compared to microseconds for legacy Platform Channels) while avoiding C-FFI memory-safety footguns ([Dart FFI vs. flutter_rust_bridge](https://medium.com/@himanshusharma_4140/dart-ffi-in-flutter-i-replaced-platform-channels-and-cut-latency-by-500x-d6f1da09c16f)).
  - **Caveat:** Tree-shaking unused native `.so` symbols and hot-restarting native dynamic libraries remain active tracking areas in `dart-lang/sdk#50565` ([Build Hooks Tracking](https://github.com/dart-lang/sdk/issues/50565)).

### 2.3 WebAssembly (WasmGC / Skwasm) & Standalone UI Packages

- **Web target:** `dart2wasm` targets **WasmGC** (requiring migration off `dart:html` to `package:web` + `dart:js_interop`). Following Wasm dry-runs (3.35) and CanvasKit/Skwasm unification (3.38), **Flutter 3.50 (Nov 2026)** expanded Wasm support to **Safari and Firefox** and introduced a native browser text layout preview ([Flutter 3.50](https://flutter.dev/blog/whats-new-in-flutter-3-50)).
- **Modular UI packages:** Decoupling `material_ui` and `cupertino_ui` (1.0 in 3.47; coupled SDK imports deprecated in 3.50) lets custom design systems avoid carrying Material/Cupertino bloat while allowing design-system releases independent of the Flutter SDK cadence.

## 3. Cross-Platform UI Stack Comparison for `id` (Late 2026)

| Framework                                | Language / Core FFI                           | Renderer                                                       | Android 16 KB / Modern Toolchain                          | Web / Wasm                           | Trade-Offs for `id`                                                                                                                                 |
| :--------------------------------------- | :-------------------------------------------- | :------------------------------------------------------------- | :-------------------------------------------------------- | :----------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Flutter 3.50 + `flutter_rust_bridge`** | Dart 3.14 + Rust via `dart:ffi` / Build Hooks | **Impeller** (Vulkan/Metal on mobile & desktop); Skwasm on web | Strong (AGP 9.1+, KGP 2.4+, HCPP on API 34+, SPM default) | **WasmGC** (Chrome, Safari, Firefox) | Best turnkey cross-platform UI polish + mature Android/iOS, but adds Dart runtime + second language alongside Rust; canvas-first web DOM semantics. |
| **Compose Multiplatform 1.13 + UniFFI**  | Kotlin 2.5 + Rust via UniFFI 0.32             | Skia / Skiko (Android native Compose)                          | Native Android first-class                                | Stable Wasm                          | Zero extra runtime on Android; ideal when Android-native UX and Kotlin ecosystem matter most.                                                       |
| **Dioxus 0.8 (Blitz/WebView)**           | Pure **Rust**                                 | Blitz (`wgpu`) / WebView                                       | Emerging (16 KB audit needed)                             | Wasm                                 | Single-language Rust stack with Subsecond hot-patching; younger mobile widget/accessibility maturity than Flutter.                                  |
| **Slint 1.18**                           | Rust + `.slint` DSL                           | `wgpu` / Vello / Skia                                          | Good embedded/desktop; leaner mobile widgets              | Wasm                                 | Tiny footprint & zero GC; better for embedded/appliance UIs than rich mobile social/chat apps.                                                      |
| **Tauri 2**                              | Rust + Web UI                                 | System WebView                                                 | Android WebView + capability ACLs                         | Native Web                           | Smallest binary for web-native teams, but constrained by platform WebView inconsistencies and iframe/IPC boundaries.                                |

## 4. Failure Modes & Migration Traps

1. **AGP 10 & Built-in Kotlin cliff:** Android plugins manually applying the Kotlin Gradle Plugin (even behind an AGP version check) will lose `pub.dev` score and **fail to build under AGP 10**; plugins must adopt Built-in Kotlin with `flutter: ">=3.44.0"` ([Flutter 3.50](https://flutter.dev/blog/whats-new-in-flutter-3-50)).
2. **CocoaPods read-only sunset (Dec 2026):** iOS/macOS builds still relying on CocoaPods instead of Swift Package Manager face a hard ecosystem freeze.
3. **Coupled Material/Cupertino deprecation:** Existing codebases importing `package:flutter/material.dart` must run `dart fix --apply --code=migrate_design_widgets` to move to `material_ui` / `cupertino_ui`.
4. **Canvas-rendered web accessibility & SEO:** Even with WasmGC on Safari/Firefox and native text layout preview, Flutter Web remains an app-canvas model rather than a semantic HTML/DOM framework—making it a poor fit for SEO/content-heavy `launchpad` landing pages, though viable for rich SPA tools.
5. **Dual-language FFI tax:** Maintaining Dart + Rust (`flutter_rust_bridge` + Build Hooks) is dramatically cleaner than 2023-era Platform Channels, yet still introduces a second type system, GC runtime, and FFI serialization boundary compared to pure-Rust (`Dioxus`/`Slint`) or Android-native Kotlin (`Compose` + `UniFFI`).

## 5. Concrete Relevance to `id` and `launchpad`

- **`id` (Mobile & Desktop Client):** If `id` targets **Android + iOS + Linux/macOS/Windows** from one UI codebase with a shared Rust core (Iroh, Willow/Automerge, MLS/crypto), **Flutter 3.50 + Dart Build Hooks + `flutter_rust_bridge`** is now a genuinely low-friction contender alongside **Compose Multiplatform 1.13 + UniFFI 0.32**—especially now that Impeller is default on desktop, HCPP fixes Android platform views, and Build Hooks eliminate custom Gradle/CMake plugin glue. However, for an **Android-first** `id` app with deep OS integration, native Kotlin + Jetpack Compose + UniFFI avoids the Dart runtime overhead.
- **`launchpad` (Web Apps):** Keep `launchpad` web frontends on native web/Rust-Wasm frameworks rather than Flutter Web unless sharing a single canvas-heavy mobile/desktop UI codebase is an explicit requirement.

## 6. Related Catalog Entries

- [Compose Multiplatform 1.10–1.13 & Kotlin 2.2.20–2.5.0: Stable Wasm, Nav3, Hot Reload & Android](./compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)
- [Dioxus 0.7 to 0.8-alpha (2025–2026): Subsecond Rust Hot-Patching, Blitz wgpu Native & Android 16 KB](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
- [Slint 1.16 to 1.18 (2026): Rust Declarative UI, wgpu 30, Vello Renderer & Android Insets](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
- [Tauri 2 Cross-Platform Desktop & Android (2025–2026): Capability ACLs & Streaming IPC](./tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md)
- [Android 17 ART, 16 KB Page Size & Rust JNI ABI (2026)](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md)
- [UniFFI 0.32 (`jni-parse-rs`) & Diplomat 0.17 Rust FFI (2026 Refresh)](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
- [Swift 6.3–6.4.4 (2026): Official Android SDK, NDK r30, Swift-Java C-ABI & Wasm vs. Rust UniFFI & KMP](./swift-63-to-644-2026-official-android-sdk-ndk-r30-swift-java-c-abi-implementation-wasm-40x-jskit-and-noncopyable-ownership-vs-rust-uniffi-and-kmp-for-id-2026.md)

## 7. Primary Sources

- [What's new in Flutter 3.50 (Nov 11, 2026)](https://flutter.dev/blog/whats-new-in-flutter-3-50)
- [What's new in Flutter 3.47 — Standalone UI Packages & Impeller on Desktop (Aug 12, 2026)](https://flutter.dev/blog/whats-new-in-flutter-3-47)
- [What's new in Flutter 3.44 — Hybrid Composition++, SPM Default & Impeller Vulkan (May 2026)](https://flutter.dev/blog/whats-new-in-flutter-3-44)
- [Announcing Flutter 3.38 & Dart 3.10 — Build Hooks & Dot Shorthands (Nov 12, 2025)](https://flutter.dev/blog/announcing-flutter-3-38-dart-3-10-building-the-future-of-apps)
- [Announcing Dart 3.10 — Stable Build Hooks & Analyzer Plugins (Nov 12, 2025)](https://dart.dev/blog/announcing-dart-3-10)
- [Announcing Dart 3.12 — Private Named Parameters, Primary Constructors & Git LFS (May 20, 2026)](https://dart.dev/blog/announcing-dart-3-12)
- [Flutter & Dart's 2026 Roadmap](https://flutter.dev/blog/flutter-darts-2026-roadmap)
- [dart-lang/sdk#50565 — Build Hooks & Code Assets Tracking](https://github.com/dart-lang/sdk/issues/50565)
- [RedLineSoft: Flutter for Production Apps in 2026 (Aug 12, 2026)](https://blog.redlinesoft.net/posts/flutter-whats-new-production-apps-2026/)
