---
slug: tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026
title: "Tauri 2 (2025–2026): Cross-Platform Desktop & Android/iOS Architecture, Capability ACLs, Streaming IPC Channels & Linux/Android iframe Security Caveats"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - tauri-2-capability-acls-vs-native-kotlin-uniffi-for-id-android.md
  - rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026.md
---

# `Tauri 2` (2025–2026): Cross-Platform Desktop & Android/iOS Architecture, Capability ACLs, Streaming IPC Channels & Linux/Android `<iframe>` Security Caveats

## Summary

**`Tauri 2`** extends the Rust-backend + OS-WebView shell model from desktop to **Android and iOS**, replacing v1's string-serialized IPC and coarse allowlist with **custom-protocol HTTP-like IPC**, streaming **`tauri::ipc::Channel`** primitives, asynchronous URI scheme handlers (`register_asynchronous_uri_scheme_protocol`), and fine-grained per-window/per-platform **Capability ACLs** (`src-tauri/capabilities/`). Its Nov 5, 2026 security documentation also highlights a critical platform caveat: **on Linux and Android, Tauri cannot distinguish IPC requests originating from an embedded `<iframe>` vs. the parent window itself**.

## Architecture & Key Capabilities

- **Rust Main Process + OS WebView**:
  - Isolates system access (FS, crypto, networking, native plugins) inside Rust while rendering UI in the OS WebView—avoiding Electron's bundled Chromium runtime and shrinking binary and memory footprints.
  - **Revamped IPC & Channels**: Replaces slow JSON-string bridge calls with custom URI protocols, async URI scheme handlers (avoiding main-thread stalls), and **`tauri::ipc::Channel`** for high-throughput Rust-to-frontend streaming.
  - **Mobile & Native Plugins**: Ships mobile bindings for notifications, dialogs, NFC, barcode scanning, biometric auth, clipboard, deep links (`RunEvent::Opened`), `rustls-tls`, and experimental `multiwebview`.
- **Capability-Based Security Model (`v2.tauri.app/security/capabilities/`, Nov 5, 2026)**:
  - Capabilities are scoped by **window labels** (not titles) and target OS (`linux`, `macOS`, `windows`, `iOS`, `android`) so desktop-only plugins stay disabled on mobile.
  - Overlapping capabilities targeting the same window **merge their permissions**—requiring strict separation between high-privilege shell windows and untrusted content views.

## Design Trade-Offs & Failure Modes

- **Linux & Android `<iframe>` Boundary Gap**: Because Linux WebKitGTK and Android WebView cannot reliably attribute IPC calls to an `<iframe>` separately from its host window, never embed untrusted third-party frames inside a window that holds privileged Tauri capabilities.
- **OS WebView Variance**: Avoiding a bundled browser cuts RAM/binary size, but exposes CSS/WebGPU/WebAssembly behavior differences across WebKitGTK (Linux), WebView2 (Windows), WKWebView (macOS/iOS), and Android System WebView.

## Concrete Relevance to `developing-today/code`

- **`id` & `Launchpad` Mobile/Desktop Shells**: Compare **[`Tauri 2` capability-scoped WebView shells vs. native Jetpack Compose + `UniFFI 0.32` for `id` Android](tauri-2-capability-acls-vs-native-kotlin-uniffi-for-id-android.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Mobile Android/iOS support, `tauri::ipc::Channel`, `register_asynchronous_uri_scheme_protocol`, `rustls-tls`, `multiwebview` feature flag, mobile plugins (NFC, biometric, barcode, deep links), per-OS/per-label Capability ACLs, permission merging across capabilities, and the explicit Linux/Android `<iframe>` attribution limitation are verified directly from `v2.tauri.app/blog/tauri-20/`, `v2.tauri.app/blog/tauri-2-0-0-beta/`, and `v2.tauri.app/security/capabilities/` (Nov 5, 2026).
- **Practitioner Claims**: Third-party summaries citing `50–70%` lower memory and `2–3x` faster startup vs. Electron (`levelup.gitconnected.com`) are general workload estimates and depend heavily on frontend framework weight.

## Primary Citations

- [Tauri v2 Docs — Security Capabilities & Linux/Android `<iframe>` Caution (Nov 5, 2026)](https://v2.tauri.app/security/capabilities/)
- [Tauri Blog — `Tauri 2.0` Stable Release Notes (`Channel`, Async URI Schemes, Mobile)](https://v2.tauri.app/blog/tauri-20/)
- [Tauri Blog — `Tauri v2` Architecture Overview (Revamped IPC, Permissions, Mobile APIs)](https://v2.tauri.app/blog/tauri-2-0-0-beta/)
- [Level Up Coding — `Tauri` vs. Electron Architecture & Performance Overview (Mar 1, 2025)](https://levelup.gitconnected.com/tauri-the-future-of-cross-platform-app-development-in-2025-77451d11f685)
