# React Native 0.82–0.89 (2025–2026): New Architecture Only, Hermes V1, JSI C++ ABI, AGP 9, SwiftPM & `uniffi-bindgen-react-native` 0.31 vs. Compose, Flutter, and Tauri for `id`

- **Status**: Researched (2026-12-27)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Program Alignment**: Research Library (`Refs #20785`), `pkgs/id` Android/Rust FFI, `launchpad` cross-platform UI
- **Licenses**: MIT (React Native, Hermes), MPL-2.0 (`uniffi-bindgen-react-native` / UniFFI ecosystem)
- **Next Refresh**: 2027-06-27

## 1. Executive Summary & Verdict for `id` and `launchpad`

Between **October 2025 (`0.82`)** and **December 2026 (`0.89`)**, **React Native** completed its multi-year architectural transition and aggressively modernized its native toolchain:

1. **Legacy Architecture Gone (`0.82`–`0.85`)**: Starting with `0.82` (Oct 8, 2025), `newArchEnabled=false` and `RCT_NEW_ARCH_ENABLED=0` are ignored—**Fabric, TurboModules, and the JSI C++ ABI** are the sole runtime path, with legacy bridge classes (`CatalystInstanceImpl`, old `<ReactCommon/...>` headers) actively removed across `0.84`–`0.85`.
2. **Hermes V1 & Modern Web Parity (`0.84`–`0.89`)**: `0.84` (Feb 2026) made **Hermes V1** the default JS engine alongside precompiled iOS binaries; `0.87` made the **Strict TypeScript API** default with **AGP 9** + `compileSdk 37`; `0.88` shipped **Web-based event dispatching** and **`ArrayBuffer` for Java TurboModules**; `0.89` (Dec 9, 2026) made **Swift Package Manager (SwiftPM)** and the **Shared Animation Backend** default, adding `structuredClone` and `DOMException`.
3. **Rust FFI via `uniffi-bindgen-react-native` (`0.31.0-8`, Nov 24, 2026)**: `jhugman/uniffi-bindgen-react-native` (`ubrn`) bridges Mozilla UniFFI Rust crates directly into React Native **JSI C++ TurboModules (`jsi` / `jsi2`)**, **WebAssembly (`web` / `wasm2`)**, **Node (`@ubjs/node`)**, and **Electron (`@ubjs/electron`)**, solving Hermes GC finalization (`jsi2` C++ destructor polyfill for `FinalizationRegistry`), hot-reload stale handle crashes (low-bit pointer tagging), and `wasm-bindgen` version skew.

**Verdict for `developing-today/code` (`id`, `launchpad`)**: Keep `pkgs/id` Android on **native Kotlin + Jetpack Compose + UniFFI** (or Compose Multiplatform / Tauri 2 where appropriate) rather than adopting React Native—adding Hermes + Metro + C++ JSI/Yoga glue duplicates tooling we do not need when our Rust core already binds cleanly to Kotlin via UniFFI `0.32`. **However**, if `launchpad` or a future partner mobile surface ever requires a TypeScript/React mobile shell over our Rust crates, **`ubrn` (`jsi2` + `wasm2`)** is now a mature, UniFFI-native FFI path—and its low-bit handle-tagging and `wasm-bindgen` CLI decoupling patterns are directly reusable in our own Rust FFI tooling.

## 2. Architecture: JSI C++ ABI, Fabric, TurboModules & Hermes V1

React Native's New Architecture replaces the asynchronous JSON-over-bridge model with synchronous C++ host objects:

- **JSI (JavaScript Interface)**: A C++ ABI allowing JS (Hermes V1) to hold direct references to C++ `HostObject` instances and invoke native methods synchronously without JSON serialization. In `0.88`, Java/Kotlin TurboModules gained zero-copy-friendly **`ArrayBuffer`** support across the boundary.
- **Fabric & Shared Animation Backend**: The C++ shadow tree (with `YogaNode` migrated to Kotlin on Android in `0.85`) renders directly onto native views with synchronous layout measurement (`getBoundingClientRect()`, DOM-like component refs in `0.82`) and a unified **Shared Animation Backend** (default in `0.89`).
- **Hermes V1 (Default since `0.84`)**: Ahead-of-time bytecode compilation with compiler/VM optimizations (reported by Meta to improve bundle load and TTI on the Expensify benchmark app when introduced in `0.82`), eliminating JIT overhead on iOS and Android ART.
- **Native Build & Distribution Shift**: Precompiled iOS `React.XCFramework` binaries (`0.84`), **SwiftPM default** (`0.89`, phasing out CocoaPods), **AGP 9 + Gradle 9 + Kotlin 2.0+** (`0.87`), and Software Mansion's Maven caching proxy (Dec 10, 2026) to relieve binary download bottlenecks.

## 3. 2025–2026 React Native & `ubrn` Release Timeline

| Release                                      | Date         | Verified Highlights & Breaking / ABI Changes                                                                                                                                                                                                                                                        |
| -------------------------------------------- | ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **React Native `0.82`**                      | Oct 8, 2025  | **New Architecture only** (`newArchEnabled=false` ignored); React `19.1.1`; DOM Node APIs on refs; Android `debugOptimized` C++ variant; experimental Hermes V1; Gradle `9.0.0`; old `<ReactCommon/CallbackWrapper.h>` & `deepCopyJSI*` removed.                                                    |
| **React Native `0.84`**                      | Feb 11, 2026 | **Hermes V1 by default**; precompiled iOS binaries by default; Legacy Architecture components actively removed; Node.js `22` minimum.                                                                                                                                                               |
| **React Native `0.85`**                      | Apr 7, 2026  | **New Animation Backend**; Metro TLS support; Jest preset split to `@react-native/jest-preset`; `CatalystInstanceImpl` removed; `YogaNode` migrated to Kotlin on Android; `0.82.x` reaches EOL.                                                                                                     |
| **React Native `0.86`**                      | Jun 11, 2026 | Comprehensive Android 15+ edge-to-edge support; DevTools improvements; zero user-facing breaking changes.                                                                                                                                                                                           |
| **React Native `0.87`**                      | Aug 11, 2026 | **Strict TypeScript API by default**; Metro `0.87` (2x faster source maps, 50% lower memory, `metro.config.mts`); experimental SwiftPM; **AGP 9**, `compileSdk 37`, `minCompileSdk 34`, Kotlin `2.0+` (bundled `2.2.0`), Node `>= 22.13.0`.                                                         |
| **React Native `0.88`**                      | Oct 16, 2026 | **Web-based event dispatching by default**; variable fonts (`fontVariationSettings`); **`ArrayBuffer` for Java TurboModules**; iOS `SceneDelegate`; React `19.3.0`; zero user-facing breaking changes.                                                                                              |
| **React Native `0.89`**                      | Dec 9, 2026  | **SwiftPM by default**; **Shared Animation Backend by default**; `structuredClone` & `DOMException`; `useAppState` hook; React DevTools 8; `0.90.x` scheduled Feb 8, 2027.                                                                                                                          |
| **`uniffi-bindgen-react-native` `0.31.0-8`** | Nov 24, 2026 | `jsi2` C++ destructor polyfill for `FinalizationRegistry` (`#525`); fixed JSI `RustBuffer` callback leaks (`#510`); low-bit handle tagging fixes hot-reload crashes (`#458`); shells out to user's `wasm-bindgen` CLI (`#454`); added `@ubjs/electron` (`#520`) & V8 memory-cage copy fix (`#514`). |

## 4. `uniffi-bindgen-react-native` (`ubrn`) Deep Dive: Rust-to-JSI/Wasm/Node FFI

`uniffi-bindgen-react-native` demonstrates the real-world failure modes of binding Rust `Arc` ownership and async futures to garbage-collected JS runtimes (Hermes, V8, browser Wasm):

- **GC Finalization Without Native `FinalizationRegistry` (`#525`)**: In `jsi2`, Rust objects dropped in JS without explicit `uniffiDestroy()` calls previously leaked if Hermes lacked/delayed `FinalizationRegistry`. `0.31.0-8` attaches C++ host-object destructors so Hermes GC deterministically frees Rust `Arc` handles.
- **Hot-Reload Stale Foreign Handle Tagging (`#458`)**: After a React Native Fast Refresh, the JS handle map resets while Rust still holds callback-interface handles. Previously, `FfiConverterObjectWithCallbacks.lift` fell through to the Rust pointer path and incremented a refcount on an integer handle (UB/crash). `ubrn` now tags handles by the low bit (**odd = foreign handle, even = aligned Rust `Arc` pointer**) and throws `UnexpectedStaleHandle` safely on stale reloads.
- **Decoupling `wasm-bindgen` CLI Version Locks (`#454`)**: Linking `wasm-bindgen-cli-support` in-process broke whenever downstream crates (e.g., `matrix-rust-sdk` / `web-sys`) bumped `wasm-bindgen` (e.g., `0.2.114` -> `0.2.127`). Shelling out to the project's `wasm-bindgen` binary (`UBRN_WASM_BINDGEN`) and inspecting the Wasm descriptor section eliminated lockstep release coupling.
- **V8 External-Buffer Memory Cage (`#514`)**: In Electron (`@ubjs/electron` / `@ubjs/node`), V8's sandbox memory cage rejects external Rust-allocated buffers; `ubrn` detects and copies buffers safely at the boundary while running an async poll loop on the worker/Node side (`#517`).

## 5. Design Trade-offs & Failure Modes

- **C++ ABI Churn & Header Breaks**: Moving from Java/ObjC bridges to C++ JSI improved latency but coupled native modules tightly to React Native's C++ headers (e.g., `0.82` deleting `<ReactCommon/CallbackWrapper.h>` and `CxxSharedModuleWrapper`).
- **Debug Build C++ Overhead**: Unoptimized C++ debug builds made animations sluggish until `0.82` introduced Android's `--mode debugOptimized` variant (trading C++ debugger attachment for usable frame pacing).
- **Rapid 2-Month Release Cadence & Short Support Windows**: With `0.82.x` reaching EOL when `0.85` shipped (6 months later) and `0.87` jumping straight to AGP 9 + `compileSdk 37` + Node 22.13, maintaining a React Native app requires continuous dependency upgrades across Node, Metro, Gradle, Kotlin, and SwiftPM.
- **Callback Buffer & Async Cancellation Leaks**: As `ubrn` `#510`, `#469`, and `#516` show, Rust-to-JS callback interfaces are subtle—forgetting to free `RustBuffer` arguments passed into JS callbacks or racing async cancellation against Rust wakers causes silent memory leaks or deadlocks.

## 6. Comparative Matrix for `id` & `launchpad` (2026)

| Dimension                    | React Native `0.89` + `ubrn 0.31`            | Compose Multiplatform `1.13` + UniFFI `0.32` | Flutter `3.44` + FRB             | Tauri 2 (Desktop + Android)       |
| ---------------------------- | -------------------------------------------- | -------------------------------------------- | -------------------------------- | --------------------------------- |
| **UI Language / Runtime**    | TypeScript + React 19.3 + Hermes V1          | Kotlin 2.2–2.5 + Skiko / Android View        | Dart 3.10+ + Impeller Vulkan     | WebView (TS/Rust) + Rust host     |
| **Rust FFI Path**            | `ubrn` (`jsi2` C++ TurboModules + `wasm2`)   | UniFFI `0.32` JNI / Kotlin coroutines        | `flutter_rust_bridge` (Dart FFI) | Native Rust IPC / channels        |
| **Native ABI / Build Stack** | Node 22 + Metro + AGP 9 + SwiftPM + C++      | Gradle 9 / AGP 9 + Kotlin + NDK              | Flutter SDK + Dart + NDK         | Cargo + WebView + Gradle/NDK      |
| **Wasm / Web Story**         | Separate (`react-native-web` + `ubrn wasm2`) | Stable Kotlin/Wasm (`1.10+`)                 | WasmGC (`3.35+`)                 | Native web frontend               |
| **Fit for `pkgs/id`**        | Low (redundant JS/Metro/C++ layer)           | **High** (shares Kotlin/UniFFI stack)        | Medium (adds Dart toolchain)     | Medium-High (`launchpad` desktop) |

## 7. Actionable Takeaways for `developing-today/code`

1. **Adopt Low-Bit Handle Tagging in Custom Rust FFI Boundaries**: Whenever `id` or `roc` hosts pass mixed foreign-ID / native-pointer handles across a hot-reloadable boundary (C ABI, JNI, or Wasm), adopt `ubrn`'s `odd = foreign handle, even = aligned pointer` invariant so stale handles fail fast with a typed error instead of corrupting refcounts.
2. **Never Pin `wasm-bindgen-cli-support` In-Process in Repo Tooling**: Follow `ubrn` `#454`—invoke the Nix-pinned `wasm-bindgen` binary out-of-process so Cargo `wasm-bindgen` updates never break custom build scripts.
3. **Keep `pkgs/id` Android Pure Kotlin + UniFFI**: Avoid introducing Node 22 + Metro + Hermes V1 + C++ JSI maintenance overhead into `developing-today/code` unless a dedicated React/TypeScript mobile product requirement emerges.
4. **Track `ArrayBuffer` & V8 Sandbox Constraints**: For any Node/Electron/`launchpad` native Rust addon, explicitly test V8 memory-cage external-buffer rules (`#514`) rather than assuming zero-copy `ExternalArrayBuffer` is allowed in hardened runtimes.

## 8. Fact vs. Claim vs. Speculation Audit

- **Verified Facts**: React Native `0.82`–`0.89` release dates, feature flags, AGP 9 / Kotlin 2.0+ / Node 22.13 / `compileSdk 37` requirements, SwiftPM default (`0.89`), and `0.90.x` schedule from official `reactnative.dev` blog/release pages; `uniffi-bindgen-react-native` `0.31.0-8` commits and PRs (`#454`, `#458`, `#469`, `#510`, `#514`, `#517`, `#520`, `#525`).
- **Vendor Claims**: Meta's Expensify TTI/bundle-load speedup claims for Hermes V1 and Metro `0.87`'s "2x faster source maps / 50% less memory" figures come from official release posts and should be benchmarked on representative repo bundles if ever evaluated.
- **Speculation / Forward-Looking**: Long-term convergence of React Native's DOM/Web APIs (`structuredClone`, `DOMException`, Web-based event dispatching) with browser runtimes may further reduce `react-native-web` friction in `0.90+`, but native C++ JSI complexity remains inherent.

## 9. Related Research Catalog Articles

- [UniFFI 0.32 (`jni-parse-rs`) & Diplomat 0.17 Rust FFI (2026 Refresh)](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
- [Embedded JS Runtimes (2025–2026): QuickJS-NG vs. Boa, Brimstone & Hermes V1](./embedded-js-runtimes-2025-2026-quickjs-ng-rquickjs-rustsec-2026-0709-vs-boa-022-brimstone-and-hermes-v1-for-id-launchpad-and-android-2026.md)
- [Compose Multiplatform 1.10–1.13 & Kotlin 2.2.20–2.5.0](./compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)
- [Flutter 3.35–3.44 & Dart 3.10 (Impeller Vulkan, Package FFI, WasmGC & FRB)](./flutter-335-to-344-and-dart-310-2025-2026-impeller-vulkan-build-hooks-package-ffi-wasm-gc-hybrid-composition-and-flutter-rust-bridge-vs-compose-dioxus-and-slint-for-id-2026.md)
- [Tauri 2 Cross-Platform Desktop & Android (2025–2026)](./tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md)
- [Gradle 9.0–9.9.2 & AGP 9.0–9.4.1 Configuration Cache & Isolated Projects](./gradle-90-to-992-and-agp-90-to-941-configuration-cache-isolated-projects-kotlin-dsl-incremental-and-security-advisories-2026.md)

## 10. Primary Sources

- [React Native Official Blog (`0.84`–`0.89`, 2026)](https://reactnative.dev/blog)
- [React Native Releases Overview (`0.89.x` active, `0.90.x` schedule)](https://reactnative.dev/releases/overview)
- [React Native 0.85 Release Post (Apr 7, 2026)](https://reactnative.dev/blog/2026/04/07/react-native-0.85)
- [React Native 0.87 Release Post — Strict TypeScript, Metro 0.87, AGP 9 (Aug 11, 2026)](https://reactnative.dev/blog/2026/08/11/react-native-0.87)
- [React Native v0.82 Release Summary (New Architecture Only)](https://www.reactnative.com/react-native-v0-82-released)
- [React Native Legacy Architecture Removal Migration Guide (Dec 22, 2026)](https://developermill.com/blog/react-native-new-architecture-migration-legacy-removed)
- [jhugman/uniffi-bindgen-react-native Releases (`0.31.0-8`, Nov 24, 2026)](https://github.com/jhugman/uniffi-bindgen-react-native/releases)
- [jhugman/uniffi-bindgen-react-native Commits (`jsi2`, `@ubjs/electron`, `#525`)](https://github.com/jhugman/uniffi-bindgen-react-native/commits)
