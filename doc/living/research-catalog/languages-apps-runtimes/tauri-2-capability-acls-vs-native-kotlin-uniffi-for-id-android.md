---
slug: tauri-2-capability-acls-vs-native-kotlin-uniffi-for-id-android
title: "Comparing Tauri 2 Capability-Scoped WebViews vs. Native Kotlin + UniFFI 0.32 for id Android"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md
---

# Comparing `Tauri 2` Capability-Scoped WebViews vs. Native Kotlin + `UniFFI 0.32` for `id` Android

## Starter Summary

Applies [`Tauri 2`'s Android/iOS support, `tauri::ipc::Channel`, Capability ACLs, and Linux/Android `<iframe>` security caveat](tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md) to `id` mobile shell architecture.

## Key Questions for `r2` Promotion

1. **Security Isolation**: Verify whether `id` embeds third-party/user HTML content that would trip Tauri 2's Linux/Android `<iframe>` attribution limitation.
2. **Startup & Battery**: Benchmark `Tauri 2` Android WebView cold start vs. native Jetpack Compose + `UniFFI 0.32` (`kotlin-jni`).

## Primary Citations

- [Tauri v2 Docs — Security Capabilities](https://v2.tauri.app/security/capabilities/)
