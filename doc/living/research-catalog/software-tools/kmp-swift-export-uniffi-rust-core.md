---
slug: kmp-swift-export-uniffi-rust-core
title: "Pairing Rust UniFFI Cores with Kotlin Multiplatform & Swift Export for Android/iOS"
category: software-tools
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - kotlin-compose-multiplatform-110-android-ios-wasm-2026.md
  - ../crosscutting/latency-ladder.md
---

# Pairing Rust UniFFI Cores with Kotlin Multiplatform & Swift Export for Android/iOS

## Starter Summary

Combines a shared Rust domain/crypto/sync core (via **UniFFI + 16 KB-aligned `cargo-ndk` (see Lane 3 Batch 019 `android-rust-ndk-16kb-pages-uniffi-2026.md`)**) with **[Kotlin Multiplatform / Compose Multiplatform `1.10`](kotlin-compose-multiplatform-110-android-ios-wasm-2026.md)** UI and Swift Export (`suspend`/`Flow`) for mobile apps.

## Key Questions for `r2` Promotion

1. **Single-FFI vs. Dual-FFI**: Decide whether iOS should call Rust UniFFI directly from SwiftUI or route through a shared KMP ViewModel layer.
2. **Async Stream Bridging**: Map Rust `async` channels cleanly to Kotlin `Flow` and Swift `AsyncSequence`.

## Primary Citations

- [JetBrains — KMP & Compose Multiplatform Roadmap](https://blog.jetbrains.com/kotlin/2025/08/kmp-roadmap-aug-2025/)
