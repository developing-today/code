---
slug: kotlin-compose-multiplatform-110-android-ios-wasm-2026
title: "Kotlin Multiplatform & Compose Multiplatform 1.8–1.10 (2025–2026): Android/iOS/Desktop/Wasm UI & Swift Export"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - kmp-swift-export-uniffi-rust-core.md
  - ../crosscutting/latency-ladder.md
---

# Kotlin Multiplatform & Compose Multiplatform `1.8`–`1.10` (2025–2026): Android/iOS/Desktop/Wasm UI & Swift Export

## Summary

Through **Compose Multiplatform `1.8`–`1.10.0`** (2025–Jul 2026), JetBrains' Kotlin Multiplatform (KMP) ecosystem expanded from shared mobile business logic into a unified declarative UI and concurrency stack spanning **Android, iOS, JVM Desktop, macOS, JS, and WebAssembly (`Kotlin/Wasm`)**—adding Compose for Web Beta, Compose Hot Reload, Windows/Linux KMP IDE plugin support, and **Swift Export** with native `suspend`/`Flow` interoperability.

## Architecture & Evolution

- **Compose Multiplatform `1.8` -> `1.10.0` (2025–Jul 2026)**:
  - Multi-target ecosystem libraries (e.g., Decompose `compose 1.10.0`, Jul 27, 2026) ship unified artifacts across `iOS`, `Android`, `JVM`, `Wasm`, `JS`, and `macOS`.
  - Key milestones from JetBrains' KMP roadmap: **Compose Multiplatform for Web in Beta**, commonized `@Preview` annotations, **Compose Hot Reload**, reworked iOS text input, and **Windows/Linux IDE plugin support** (wizard, preflight checks, Android/web/desktop/server runs).
- **Direct Swift Export (`suspend` + `Flow`)**:
  - Replaces legacy Objective-C header bridging with direct Swift Export supporting Kotlin `suspend` functions and `Flow` streams natively in Swift concurrency—targeting stable idiomatic Swift/Kotlin interop in 2026.

## Design Trade-Offs & Failure Modes

- **Apple Tooling Gate**: Even with Windows/Linux KMP IDE plugin support, Apple toolchain restrictions still prevent Swift compilation and iOS run configurations outside macOS.
- **UI Parity vs. Native Core Split**: Teams that want 100% platform-native UIs (Jetpack Compose on Android + SwiftUI on iOS) still pair KMP or a **[Rust UniFFI core](kmp-swift-export-uniffi-rust-core.md)** with thin native UI shells instead of sharing every pixel via Skia/Compose on iOS/Web.

## Cross-Platform, Wasm & Android Implications

- First-class on Android (Jetpack Compose native), strong on JVM Desktop and iOS, and increasingly viable on browser **WasmGC** (`Kotlin/Wasm`), though Wasm bundle size remains larger than lean Rust/vanilla-Web frontends.

## Concrete Relevance to `developing-today/code`

- **Mobile & Companion Apps (`id`, `launchpad`)**: For Android-first apps backed by our Rust core crates (`cargo-ndk` + UniFFI + 16 KB page alignment), Jetpack Compose / Compose Multiplatform provides a clean declarative UI shell without rewriting crypto/sync logic in Kotlin.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: JetBrains' KMP/Compose roadmap items (Compose for Web Beta, Compose Hot Reload, commonized `@Preview`, Windows/Linux KMP IDE plugin without iOS/Swift builds, Swift Export `suspend`/`Flow` 2026 target) and `1.8`–`1.10.0` multi-target release dates (`2026-07-27`) are documented on `blog.jetbrains.com` and `klibs.io`.

## Primary Citations

- [JetBrains — What's Next for Kotlin Multiplatform & Compose Multiplatform](https://blog.jetbrains.com/kotlin/2025/08/kmp-roadmap-aug-2025/)
- [Klibs.io — Compose 1.10.0 Multi-Target Ecosystem Package (Jul 27, 2026)](https://klibs.io/package/ru.vladislavsumin.core.decompose/compose/1.8.0)
