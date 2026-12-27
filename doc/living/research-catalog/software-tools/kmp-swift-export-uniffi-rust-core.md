---
slug: kmp-swift-export-uniffi-rust-core
title: "Pairing Rust UniFFI Cores with Kotlin Multiplatform & Swift Export for Android/iOS"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - kotlin-compose-multiplatform-110-android-ios-wasm-2026.md
  - ../crosscutting/latency-ladder.md
---

# Pairing Rust `UniFFI` Cores with Kotlin Multiplatform & Swift Export for Android/iOS

## Executive Summary

With **Kotlin `2.5.0` Swift Export** reaching **Beta on December 9, 2026** ([JetBrains Kotlin Blog](https://blog.jetbrains.com/kotlin/2026/12/swift-export-goes-beta/)), mobile teams can expose shared Kotlin Multiplatform (KMP) state machines directly to Swift—including `suspend fun` (`try await`), typed `Flow` (`AsyncSequence`), and cooperative Swift Task cancellation—without an Objective-C bridging layer. When the underlying domain, cryptography, and sync core is written in **Rust** and exported via **Mozilla `UniFFI`**, however, routing iOS calls through a KMP ViewModel introduces a **dual-FFI hop** (Rust -> C ABI -> Kotlin/Native `cinterop` -> Swift Export) and locks iOS to **iOS 18+** (Swift Export's Beta minimum deployment target). For `developing-today/code`, the cleaner split is **Single-FFI Direct (`UniFFI` -> Kotlin on Android, `UniFFI` -> Swift directly on iOS)** when SwiftUI drives iOS UI, reserving **KMP + Compose Multiplatform `1.10` + Swift Export** strictly when sharing complex Compose UI or Kotlin ViewModels across Android and iOS justifies the extra FFI boundary and iOS 18+ floor.

## 1. Architecture, History & Evolution

- **Mozilla `UniFFI` (`0.28+`)**: Generates idiomatic Kotlin (JVM/Android via JNA/JNI) and Swift (direct C-ABI modulemap) bindings from Rust proc-macros (`#[uniffi::export]`) or `.udl` files, including native async `Future` polling (`suspend fun` in Kotlin, `async`/`await` in Swift) and foreign-implemented `CallbackInterface` traits ([UniFFI Async/Future Guide](https://mozilla.github.io/uniffi-rs/0.28/futures.html); [`uniffi::ffi` docs.rs](https://docs.rs/uniffi/latest/uniffi/ffi/index.html)).
- **Kotlin Multiplatform & Swift Export Beta (Dec 2026)**: Historically, KMP exported to iOS through an Objective-C header layer, erasing Swift value semantics, losing `Flow` typing, and requiring third-party tools like SKIE. Kotlin `2.5.0` (Dec 2026) promoted **Swift Export** to Beta alongside **SwiftPM import Beta** and Xcode 27 support, generating native Swift modules directly via the `export.swift {}` Gradle DSL (`embedSwiftExportForXcode` or `exportDebugSwiftPackage`) ([JetBrains Swift Export Beta](https://blog.jetbrains.com/kotlin/2026/12/swift-export-goes-beta/); [Kotlin `swift-export-sample`](https://github.com/Kotlin/swift-export-sample)).

## 2. Mechanics, Protocols & FFI Topologies

### Topology Comparison: Single-FFI Direct vs. Dual-FFI (Rust -> KMP -> Swift Export)

| Dimension                 | Single-FFI Direct (`UniFFI` -> Kotlin & Swift)              | Dual-FFI (`UniFFI` -> KMP -> Swift Export)                         |
| :------------------------ | :---------------------------------------------------------- | :----------------------------------------------------------------- |
| **Android Call Path**     | Compose/Kotlin -> `UniFFI` -> Rust `.so` (16 KB aligned)    | Compose/KMP -> `UniFFI` -> Rust `.so` (16 KB aligned)              |
| **iOS Call Path**         | SwiftUI -> `UniFFI` Swift bindings -> Rust `.xcframework`   | SwiftUI -> **Swift Export** -> KMP ViewModel -> `cinterop` -> Rust |
| **FFI Hops on iOS**       | **1 hop** (Rust C-ABI <-> Swift)                            | **2 hops** (Rust C-ABI <-> Kotlin/Native <-> Swift Export)         |
| **Shared UI / ViewModel** | Business logic & state live in Rust; thin native shells     | ViewModels & optional Compose Multiplatform UI shared in Kotlin    |
| **iOS Minimum Target**    | Flexible (iOS 15/16+ as set by Rust/SwiftUI)                | **iOS 18+ required** (Kotlin `2.5.0` Swift Export Beta floor)      |
| **iOS Packaging**         | XCFramework / SwiftPM (CocoaPods optional)                  | Direct Xcode Gradle phase or SwiftPM (**no CocoaPods**)            |
| **Cancellation & Async**  | Rust `Future` driven directly by Swift Concurrency executor | Swift Task cancels Kotlin coroutine -> cancels Rust `Future`       |

### Async Stream Bridging (`Rust Channel` -> `Kotlin Flow` / `Swift AsyncSequence`)

`UniFFI` natively converts single-shot Rust `async fn` / `Future` values into Kotlin `suspend fun` and Swift `async` functions, letting the foreign runtime supply the executor without mandating a Rust event loop ([UniFFI Async/Future Guide](https://mozilla.github.io/uniffi-rs/0.28/futures.html)). However, `UniFFI` does not emit a native `Stream` primitive out of the box, leaving two proven patterns for continuous Rust channels (e.g., `tokio::sync::broadcast` or `mpsc` sync events):

1. **Pull-Based `async fn next(&self) -> Option<Event>` Loop (Recommended)**:
   - Expose an opaque Rust stream handle (`#[derive(uniffi::Object)]`) with a single `#[uniffi::export] pub async fn next(&self) -> Option<Event>`.
   - Wrap it on Android in `flow { while (true) { emit(handle.next() ?: break) } }` and on iOS in `AsyncThrowingStream` calling `try await handle.next()`.
   - **Advantage**: Natural backpressure, clean structured cancellation when the Kotlin coroutine or Swift `Task` cancels, and zero `CallbackInterface` reference-cycle leaks.
2. **Push-Based `CallbackInterface` (`on_event(event)`)**:
   - Register a foreign callback trait via `uniffi::ffi` (`ForeignFutureCallback` / `RustFutureContinuationCallback`) and feed a Kotlin `callbackFlow` or Swift `AsyncStream` continuation ([`uniffi::ffi` docs.rs](https://docs.rs/uniffi/latest/uniffi/ffi/index.html)).
   - **Trade-Off**: Lower per-item poll overhead for high-frequency bursts, but requires explicit `close()` / weak references to avoid retaining Swift/Kotlin actors across the FFI boundary.

## 3. Failure Modes & Operational Gotchas

1. **Swift Export Beta Language Constraints (`Kotlin 2.5.0`)**: Swift Export currently prohibits subclassing generic Kotlin classes or implementing generic Kotlin interfaces in Swift, custom collection classes, enum classes nested inside sealed hierarchies, and nested types named `Type` ([JetBrains Swift Export Beta](https://blog.jetbrains.com/kotlin/2026/12/swift-export-goes-beta/)). Any KMP ViewModel exposed to Swift must flatten its API surface around these constraints.
2. **iOS 18+ Deployment Floor & No CocoaPods**: Swift Export requires Kotlin `2.5.0`, Xcode `16+` (sample targets Xcode `27`), **iOS 18+**, and rejects CocoaPods in favor of SwiftPM or direct Xcode Gradle phases ([JetBrains Swift Export Beta](https://blog.jetbrains.com/kotlin/2026/12/swift-export-goes-beta/)).
3. **Dual-FFI Serialization & Memory Overhead**: Crossing both `UniFFI` (`RustBuffer` copy) and Kotlin/Native -> Swift Export doubles serialization and allocation churn for large byte payloads (e.g., `id` blobs, sync snapshots, or arcade frame buffers). Large binary reads should pass file descriptors, shared paths, or stay single-FFI.
4. **Android 16 KB ELF Page Alignment**: Rust `.so` libraries built via `cargo-ndk` for `arm64-v8a` must link with `-Wl,-z,max-page-size=16384` (NDK `r27+`/`r29`) to satisfy Google Play's Android 15+ 16 KB page-size mandate, independent of whether Kotlin/KMP or pure Android Compose hosts the UI.
5. **Module Visibility Leakage in KMP**: In multi-module Gradle builds, `SwiftExportVisibility.HIDDEN` generates empty Swift stub classes for inherited types while `SwiftExportVisibility.EXPOSED` re-exports implementation dependencies ([`swift-export-sample`](https://github.com/Kotlin/swift-export-sample))—misconfiguration can accidentally expose internal UniFFI wrapper types to SwiftUI consumers.

## 4. Benchmarks, Performance & Cross-Platform / Wasm Implications

- **Latency Budget**: Each `UniFFI` call incurs a `RustBuffer` serialization/deserialization step; keeping hot loops inside Rust and crossing the FFI boundary at coarse UI-intent granularity (consistent with [`../crosscutting/latency-ladder.md`](../crosscutting/latency-ladder.md)) matters far more than whether Kotlin or Swift sits above the C ABI.
- **WebAssembly Symmetry**: Compose Multiplatform `1.10` targets `Kotlin/Wasm` for browser UI ([`kotlin-compose-multiplatform-110-android-ios-wasm-2026.md`](kotlin-compose-multiplatform-110-android-ios-wasm-2026.md)), while Rust cores compile to `wasm32-unknown-unknown` via `wasm-bindgen`. Keeping domain/crypto/sync state inside Rust rather than Kotlin ensures browser (`Launchpad`), desktop (`id`), Android, and iOS share a single audited core without rewriting crypto in Kotlin/Wasm.

## 5. Epistemic Boundary: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - Kotlin `2.5.0` Swift Export entered Beta on December 9, 2026, eliminating the Objective-C layer and supporting `suspend fun` -> `try await`, `Flow` -> typed `AsyncSequence`, Swift Task cancellation, Xcode `16+`, iOS `18+`, SwiftPM generation, and no CocoaPods ([JetBrains Swift Export Beta](https://blog.jetbrains.com/kotlin/2026/12/swift-export-goes-beta/); [`swift-export-sample`](https://github.com/Kotlin/swift-export-sample)).
  - `UniFFI` natively bridges Rust `Future` / `async fn` and `#[async_trait]` to foreign executors (`suspend fun` in Kotlin, `async`/`await` in Swift) and supports foreign callback interfaces via `uniffi::ffi` ([UniFFI Async/Future Guide](https://mozilla.github.io/uniffi-rs/0.28/futures.html); [`uniffi::ffi` docs.rs](https://docs.rs/uniffi/latest/uniffi/ffi/index.html)).
- **Vendor / Author Claims**:
  - JetBrains' positioning that Swift Export minimizes migration issues during Beta while "changes are still possible" reflects roadmap intent rather than finalized ABI stability ([`swift-export-sample`](https://github.com/Kotlin/swift-export-sample)).
- **Speculation / Open Validation**:
  - Exact microsecond overhead and peak heap delta of Dual-FFI (`Rust -> UniFFI -> Kotlin/Native -> Swift Export`) vs. Single-FFI (`Rust -> UniFFI -> Swift`) on a 1,000-event/sec `id` sync stream has not yet been profiled on physical iOS 18 hardware.

## 6. Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id` (Android & iOS Clients)**: **Default to Single-FFI Direct (`UniFFI` -> Kotlin/Compose on Android, `UniFFI` -> Swift/SwiftUI on iOS)** with pull-based `async fn next()` stream handles so `id`'s Rust core owns state, crypto, and sync once without paying a Dual-FFI hop or an iOS 18+ lock-in. Revisit KMP + Swift Export only if a shared Compose Multiplatform UI screen set becomes mandatory across Android and iOS.
- **`Launchpad` & `Roc`**: `Launchpad` browser/PWA surfaces reuse the exact same Rust core via `wasm-bindgen`, while `Roc` mobile arcade shells use direct native FFI (`cargo-ndk` 16 KB aligned) rather than KMP wrappers in the render loop.
- **`Super` & `Fleet`**: `Fleet` CI builds and caches the `UniFFI` Android (`arm64-v8a`, 16 KB aligned) and iOS (`.xcframework`) artifacts via Nix/Attic so mobile developers consume prebuilt native cores without full Rust cross-compiles.

## 7. Primary Citations

1. [JetBrains Kotlin Blog — Swift Export Goes Beta: A Swift API for Your Shared Kotlin Code (Dec 9, 2026)](https://blog.jetbrains.com/kotlin/2026/12/swift-export-goes-beta/)
2. [Kotlin/swift-export-sample — Official Kotlin 2.5.0 Swift Export Multi-Module Sample (GitHub)](https://github.com/Kotlin/swift-export-sample)
3. [JetBrains Kotlin Blog — KMP & Compose Multiplatform Roadmap (Aug 2025)](https://blog.jetbrains.com/kotlin/2025/08/kmp-roadmap-aug-2025/)
4. [Mozilla UniFFI User Guide — Async/Future Support (`0.28`)](https://mozilla.github.io/uniffi-rs/0.28/futures.html)
5. [docs.rs — `uniffi::ffi` Foreign Future & Callback Interface Reference](https://docs.rs/uniffi/latest/uniffi/ffi/index.html)
