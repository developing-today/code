# Google Oboe & AAudio: Low-Latency Android Audio for C++ & Rust

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `software-tool`
- **Lane:** `lane-3 (languages-apps-runtimes)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](../topics-concepts/android-ndk-bionic-jni-performance-threading-play-packaging.md), [`mml-webaudio-chiptune.md`](mml-webaudio-chiptune.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**Google Oboe** is an open-source C++ library providing a unified low-latency audio API across Android API 16+, automatically selecting **AAudio** (with MMAP exclusive-mode support) on Android 8.1+ (API 27+) and falling back to OpenSL ES on older devices while applying hardware workarounds via `QuirksManager` ([Google Oboe GitHub](https://github.com/google/oboe), [Android Low-Latency Audio Guide](https://developer.android.com/games/sdk/oboe/low-latency-audio)).

## 2. Architecture / Mechanics (Starter Summary)

- **Key flags**: `PerformanceMode::LowLatency`, `SharingMode::Exclusive`, `Usage::Game`, native device sample rate (no forced resampling), and `2 * framesPerBurst` buffer sizing with lock-free callbacks ([Android Low-Latency Audio Guide](https://developer.android.com/games/sdk/oboe/low-latency-audio)).
- **Pending deep research**: Rust `oboe-rs` / `cpal` AAudio backend maturity, Bluetooth LE Audio / A2DP disconnect stream-reopen handling (`onErrorAfterClose`), and shared ring-buffer integration with `id-audio-mml`.

## 3. Related Entities & Relevance to `developing-today/code`

- Complements [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](../topics-concepts/android-ndk-bionic-jni-performance-threading-play-packaging.md) as the Android counterpart to Wasm `AudioWorklet` for ROC Arcade and `id-audio-mml`.

## 4. Primary Citations & Links

- [Google Oboe — GitHub](https://github.com/google/oboe)
- [Low Latency Audio — Android Game Development](https://developer.android.com/games/sdk/oboe/low-latency-audio)
