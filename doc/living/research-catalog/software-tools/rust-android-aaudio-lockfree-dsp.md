---
slug: rust-android-aaudio-lockfree-dsp
title: "Pure-Rust Lock-Free AAudio DSP & Zero-Copy Bitmap FFI for Android Games and Arcade"
category: software-tools
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - android-rust-ndk-16kb-pages-uniffi-2026.md
---

# Pure-Rust Lock-Free AAudio DSP & Zero-Copy Bitmap FFI for Android Games and Arcade

## Starter Summary

For low-latency Android games and [ROC Arcade (`#28437`)](android-rust-ndk-16kb-pages-uniffi-2026.md), opening an **AAudio** stream directly from Rust with a no-alloc, lock-free DSP audio callback driven by atomic parameters from Kotlin avoids GC pauses and JNI audio-thread stalls.

## Key Questions for `r2` Promotion

1. **AAudio Latency & Bluetooth/USB Routing**: Measure round-trip buffer latency across `PerformanceMode::LowLatency` and exclusive vs. shared AAudio streams on Android 16+.
2. **Roc Cartridge Audio Hook**: Design the minimal `extern "C"` audio-callback ring buffer between a Roc cartridge and a Rust/AAudio Android host.

## Primary Citations

- [Rust + NDK on Android: Lock-Free AAudio DSP (Sep 25, 2026)](https://www.davthecoder.com/blog)
