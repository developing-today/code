# Compose Multiplatform (`1.8`–`1.13.0`) & Kotlin (`2.2.20`–`2.5.0` Stable Wasm, 2025–2026): iOS Concurrent Rendering, Navigation 3, Hot Reload & WebGL Interop

- **Slug**: `compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026`
- **Category**: `languages-apps-runtimes`
- **Lane**: Lane 3 — Languages, Apps & Runtimes
- **Status**: `r2` (deep-dive complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Compose Multiplatform `1.13` & Kotlin `2.5` Wasm vs. Dioxus `0.8` & Slint `1.18` for `id-android`](./compose-multiplatform-113-and-kotlin-25-wasm-vs-dioxus-08-and-slint-118-for-id-android-2026.md)
  - [Gradle `9.0`–`9.9.2` & AGP `9.0`–`9.4.1`](./gradle-90-to-992-and-agp-90-to-941-configuration-cache-isolated-projects-kotlin-dsl-incremental-and-security-advisories-2026.md)
  - [Dioxus `0.7`–`0.8` Alpha](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
  - [Slint `1.16`–`1.18`](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)

## 1. Executive Summary & 2025–2026 Release Arc

Across 2025–2026, JetBrains pushed **Kotlin Multiplatform (KMP)** and **Compose Multiplatform (CMP)** from "Android-first with experimental ports" to full cross-platform maturity across Android, iOS, Desktop, and WebAssembly:

- **Kotlin Compiler Milestones**:
  - **`Kotlin 2.2.20` (Sep 10, 2025)**: Promoted **Kotlin/Wasm to Beta** with improved JS exception handling, npm dependency management, built-in browser debugging, a shared `js`/`wasmJs` source set, Kotlin/Native stack canaries + smaller release binaries, and `Long` → JS `BigInt` ([Kotlin 2.2.20 Release](https://blog.jetbrains.com/kotlin/2025/09/kotlin-2-2-20-released/)).
  - **`Kotlin 2.3.20` (Mar 16, 2026)**: Added Gradle `9.3` compatibility, Build Tools API default for Kotlin/JVM, name-based destructuring declarations, and a new C/Objective-C interop mode for Kotlin/Native ([Kotlin 2.3.20 Release](https://blog.jetbrains.com/kotlin/2026/03/kotlin-2-3-20-released/)).
  - **`Kotlin 2.5.0` (2026)**: Promoted **Kotlin/Wasm to Stable**, paired with Kotlin Toolchain `0.14`–`0.15` (TestFlight iOS publishing, `KAR` format support, agentic dev workflows) ([JetBrains Kotlin Blog](https://blog.jetbrains.com/kotlin/2025/09/kotlin-2-2-20-released/)).
- **Compose Multiplatform Milestones**:
  - **`1.8.0` (May 2025)**: Compose Multiplatform for **iOS Stable** + opt-in concurrent rendering.
  - **`1.10.0` (Jan 13, 2026)**: Unified `commonMain` `@Preview` annotation, **Navigation 3** on non-Android targets (direct navigation stack manipulation), and **Stable, bundled Compose Hot Reload** enabled by default ([Compose Multiplatform 1.10.0](https://blog.jetbrains.com/kotlin/2026/01/compose-multiplatform-1-10-0/)).
  - **`1.11.0` (May 15, 2026, bundling Jetpack Compose `1.11.1`)**: Native text input on iOS, **iOS concurrent rendering enabled by default** (offloading rendering to a dedicated render thread), Compose UI testing v2, and reworked touch/scrolling on Compose Web (`CMP-9727`) ([Compose Multiplatform 1.11.0](https://blog.jetbrains.com/kotlin/2026/05/compose-multiplatform-1-11-0/)).
  - **`1.13.0` (2026)**: Content-based sizing in SwiftUI/UIKit, **WebGL interoperability**, and faster desktop startup via **AppCDS or AOT**.

## 2. Architecture & Trade-Offs

- **Shared UI Core over Skiko / Native Android**: On Android, CMP runs on standard Jetpack Compose; on iOS, Desktop, and Web (WasmGC), it renders through Skiko (Skia bindings) with increasing native platform bridges (iOS native text input, SwiftUI/UIKit content-based sizing, WebGL interop).
- **Failure Modes & Constraints**:
  1. **WasmGC Browser Support & Bundle Weight**: Kotlin/Wasm targets WasmGC + Skiko Canvas/WebGL, producing heavier initial web payloads than DOM-native or Rust micro-Wasm apps and requiring WasmGC-capable browsers.
  2. **Gradle + Native FFI Friction**: Pairing a Kotlin/CMP UI with a Rust core (`id-android`) still requires careful JNI / UniFFI boundary management and Gradle 9 configuration-cache hygiene.
  3. **Scroll & Input Parity**: As `CMP-9727` demonstrated, canvas-rendered web UIs must continually chase native browser scrolling, accessibility, and IME fidelity.

## 3. Concrete Relevance to Our Projects (`id-android`, `Super`, `Launchpad`)

- **`id-android` Staying Native-First**: Because `id-android` already compiles a Rust JNI surface, adopting **Navigation 3**, unified `@Preview`, and **Compose Hot Reload** (bundled since CMP `1.10.0`) improves Android UI iteration speed immediately — and keeps the door open to share UI code with iOS/Desktop later without abandoning Jetpack Compose.
- **Rust vs. Kotlin/Wasm Boundary**: Use Rust + `wasm32` (or `wgpu`) for compute/protocol/arcade cores, and treat Compose Multiplatform `1.13` + Kotlin `2.5` as the ergonomic UI shell option when targeting Android + iOS first.

## 4. Primary Citations

- [Compose Multiplatform `1.10.0`: Unified `@Preview`, Navigation 3 & Stable Hot Reload (Jan 13, 2026)](https://blog.jetbrains.com/kotlin/2026/01/compose-multiplatform-1-10-0/)
- [Compose Multiplatform `1.11.0` Is Now Available (May 15, 2026)](https://blog.jetbrains.com/kotlin/2026/05/compose-multiplatform-1-11-0/)
- [Kotlin `2.2.20` Released (Sep 10, 2025) & `2.5.0` / CMP `1.13.0` Highlights](https://blog.jetbrains.com/kotlin/2025/09/kotlin-2-2-20-released/)
- [Kotlin `2.3.20` Released (Mar 16, 2026)](https://blog.jetbrains.com/kotlin/2026/03/kotlin-2-3-20-released/)
