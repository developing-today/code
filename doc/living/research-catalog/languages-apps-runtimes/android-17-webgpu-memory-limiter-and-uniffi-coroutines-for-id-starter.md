# Starter: Android 17 WebGPU, `MemoryLimiter` & UniFFI Coroutines for `id`

- **Slug**: `android-17-webgpu-memory-limiter-and-uniffi-coroutines-for-id-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b061`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Android 17 (API 37) WebView, Jetpack WebGPU & UniFFI Kotlin Coroutines (2026)](./android-17-webview-gpu-and-uniffi-kotlin-coroutines-2026.md)
  - [Android 17 ART, 16 KB Page Size & Rust JNI ABI (2026)](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md)
  - [UniFFI 0.32, jni-parse-rs & Diplomat 0.17 Rust FFI (2026 Refresh)](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)

## Goal

Define the Android 17 (API 37) runtime checklist and Rust ↔ Kotlin FFI contract for `id` and `Super` mobile clients.

## Proposed Architecture & Checks

1. **UniFFI Coroutine Contract**: Export coarse-grained async operations (`sync`, `query`, `auth`) via `#[uniffi::export(async_runtime = "tokio")]`, pass `--no-format` to `uniffi-bindgen` for CI determinism, pair every long-running `suspend fun` with an explicit Rust cancellation handle, and enforce `.use { ... }` / `AutoCloseable` ownership in Kotlin.
2. **JNA & 16 KB Page Hygiene**: Pin `net.java.dev.jna:jna:5.19.1@aar` (or `>= 5.17`), ship JNA R8 consumer rules, and run `uniffi-bindgen --library` before stripping release `.so` binaries.
3. **Android 17 Hardening**: Add `ACCESS_LOCAL_NETWORK` permission flow for LAN peer discovery, wire `ProfilingManager` `TRIGGER_TYPE_ANOMALY` for `MemoryLimiter` QA diagnostics, and route any heavy 2D/3D rendering through `androidx.webgpu` (`AndroidExternalSurface`) rather than WebView.

## Open Questions

- Benchmark `androidx.webgpu:1.0.0-alpha06` `HardwareBuffer` zero-copy import against direct Vulkan surfaces on API 37 devices.
- Track whether UniFFI `0.33+` ships a direct-JNI backend eliminating `libjnidispatch.so`.
