# Android 17 WebGPU, `MemoryLimiter`, `ACCESS_LOCAL_NETWORK` & UniFFI Coroutines for `id`

- **Slug**: `android-17-webgpu-memory-limiter-and-uniffi-coroutines-for-id-starter`
- **Category**: Android 17 Runtime Hardening & Rust ↔ Kotlin FFI
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Android 17 (API 37) WebView, Jetpack WebGPU & UniFFI Kotlin Coroutines (2026)](./android-17-webview-gpu-and-uniffi-kotlin-coroutines-2026.md)
  - [Android 17 ART, 16 KB Page Size & Rust JNI ABI (2026)](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md)
  - [UniFFI 0.32, jni-parse-rs & Diplomat 0.17 Rust FFI (2026 Refresh)](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)

## 1. Executive Summary

Targeting **Android 17 (API level 37)** for `id` and `Super` mobile clients introduces mandatory platform-level constraints across **memory enforcement**, **local-network privacy**, **cross-profile/keystore security**, and **Rust ↔ Kotlin FFI**:

1. **`MemoryLimiter` (all apps on Android 17)**: Android 17 enforces per-app RAM limits scaled to device total memory regardless of `targetSdkVersion`, surfacing kills in `ApplicationExitInfo` (`REASON_OTHER` + `"MemoryLimiter:AnonSwap"` on API 37.0/37.1; dedicated `REASON_MEMORY_LIMITER` (`17`) starting in **Android 17 QPR2 / API 37.2**) and supporting `ProfilingManager` `TRIGGER_TYPE_ANOMALY` heap dumps ([Android 17 Behavior Changes](https://developer.android.com/about/versions/17/behavior-changes-all)).
2. **`ACCESS_LOCAL_NETWORK` (apps targeting API 37+)**: Outbound/inbound LAN TCP/UDP and `.local` mDNS are **blocked by default** unless the app either uses the privacy-preserving `NsdManager` `DiscoveryRequest.FLAG_SHOW_PICKER` or declares and requests the `ACCESS_LOCAL_NETWORK` runtime permission in the `NEARBY_DEVICES` group ([Android Local Network Permission](https://developer.android.com/privacy-and-security/local-network-permission)).
3. **UniFFI `0.32` + JNA 16 KB Alignment & Thread Attachment**: UniFFI Kotlin coroutines require `kotlinx-coroutines-core >= 1.6` and JNA (`>= 5.17` / `5.19.1` to prevent Android 15+ 16 KB page-size `SIGSEGV` crashes seen in JNA `5.16.0@aar`), plus permanent JVM thread attachment (`attach_current_thread_permanently`) on Tokio worker threads ([UniFFI 0.32 Gradle Guide](https://mozilla.github.io/uniffi-rs/latest/kotlin/gradle.html), [JNA Issue #1647](https://github.com/java-native-access/jna/issues/1647)).

## 2. Android 17 Runtime Hardening Checklist

| Subsystem                                         | Android 17 (API 37) Behavior                                                                                                                                            | Scope                          | Actionable Implementation & QA Command                                                                                                                                                                                                                                                                                                                                        |
| ------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **App Memory Limits (`MemoryLimiter`)**           | Enforces RAM ceilings per process; `ApplicationExitInfo` reports `REASON_OTHER` + `"MemoryLimiter:AnonSwap"` (37.0/37.1) or `REASON_MEMORY_LIMITER` (`17`) (37.2 QPR2+) | All apps                       | Wire `ProfilingManager` `TRIGGER_TYPE_ANOMALY`; stress-test via `adb shell am memory-limiter manual <pid> <MB>` and inspect `am memory-limiter status` ([Behavior Changes](https://developer.android.com/about/versions/17/behavior-changes-all))                                                                                                                             |
| **Local Network Access (`ACCESS_LOCAL_NETWORK`)** | Blocks LAN TCP/UDP (unicast/multicast/broadcast) & `.local` mDNS by default (port 53 DNS exempt); WebViews inherit host app state                                       | Target SDK `>= 37`             | Prefer `NsdManager` `DiscoveryRequest.FLAG_SHOW_PICKER` for single-peer discovery, or request `ACCESS_LOCAL_NETWORK` for broad LAN sync; inspect TCP blocks via NDK `android_getnetworkblockedreason(sockFd) == ANDROID_NETWORK_BLOCKED_REASON_LNP` and UDP `EPERM` ([Local Network Permission](https://developer.android.com/privacy-and-security/local-network-permission)) |
| **Cross-Profile Loopback**                        | Cross-profile loopback traffic blocked by default (same-profile loopback unaffected)                                                                                    | All apps                       | Do not rely on `127.0.0.1` IPC across work/personal profiles                                                                                                                                                                                                                                                                                                                  |
| **Per-App Keystore Limits**                       | `50,000` keys for non-system apps targeting API 37+ (`200,000` for others); throws `KeyStoreException` with `ERROR_TOO_MANY_KEYS`                                       | Target SDK `>= 37`             | Never allocate per-document/per-session Keystore aliases; derive subkeys in Rust from a single hardware-backed root wrapping key                                                                                                                                                                                                                                              |
| **Background Audio Hardening**                    | Audio playback & volume APIs fail silently outside valid lifecycle; focus returns `AUDIOFOCUS_REQUEST_FAILED`; API 37+ FGS needs while-in-use capability                | All apps (stricter on `>= 37`) | Pause Kira/`sokol_audio` streams cleanly in `onPause`/`onStop`                                                                                                                                                                                                                                                                                                                |
| **Implicit URI Grants & Cleartext**               | `StrictMode` `detectImplicitUriPermissionGrant()` (hardened in Android 18); `usesCleartextTraffic` slated for deprecation                                               | All apps                       | Add explicit `FLAG_GRANT_READ_URI_PERMISSION` on `ACTION_SEND` intents; use Network Security Config XML (API 24+)                                                                                                                                                                                                                                                             |
| **Pointer Capture (Touchpad)**                    | `View.requestPointerCapture()` delivers relative mouse-like deltas by default (`POINTER_CAPTURE_MODE_RELATIVE`)                                                         | All apps                       | Simplifies desktop/Chromebook mouse+touchpad arcade controls; opt into `POINTER_CAPTURE_MODE_ABSOLUTE` only if raw finger coords are needed                                                                                                                                                                                                                                   |

## 3. Rust ↔ Kotlin FFI Contract (UniFFI `0.32` & JNA)

### 3.1 Gradle, Coroutines & 16 KB Page-Size Hygiene

- **Coroutines**: UniFFI async/Future bindings depend on `org.jetbrains.kotlinx:kotlinx-coroutines-core` (`>= 1.6`) ([UniFFI 0.32 Gradle Guide](https://mozilla.github.io/uniffi-rs/latest/kotlin/gradle.html)).
- **JNA 16 KB alignment**: JNA `5.16.0@aar` crashed with `SIGSEGV` inside `System.loadLibrary("jnidispatch")` on Android 15+ 16 KB page-size devices/emulators ([JNA Issue #1647](https://github.com/java-native-access/jna/issues/1647)). Pin a 16 KB-aligned JNA AAR (`5.19.1` is current on [java-native-access/jna](https://github.com/java-native-access/jna), `>= 5.17` minimum), ship JNA R8 keep rules, and run `uniffi-bindgen --library` before stripping release `.so` symbols.
- **Deterministic CI bindgen**: Pass `--no-format` to `uniffi-bindgen` when `ktfmt` is not pinned in CI so generated Kotlin diffs stay deterministic across machines.

### 3.2 Permanent JVM Thread Attachment for Tokio Workers

UniFFI's official Kotlin guide explicitly warns that if Rust spawns background threads (such as a multi-threaded Tokio runtime) that invoke Kotlin/Java callbacks, JNA otherwise attaches and detaches the JVM thread on **every single call**—a heavy performance penalty. Initialize a static `OnceCell<jni::JavaVM>` via an exported `Java_...` init function (using `#[unsafe(export_name = "...")]` on Rust `1.85+`) and attach every Tokio worker once via `tokio::runtime::Builder::new_multi_thread().on_thread_start(|| vm.attach_current_thread_permanently().unwrap())` ([UniFFI 0.32 Gradle Guide](https://mozilla.github.io/uniffi-rs/latest/kotlin/gradle.html)).

### 3.3 Coarse-Grained Async Boundary & Ownership

- Export coarse-grained `suspend fun` operations (`sync`, `query`, `auth`) rather than chatty per-item FFI calls.
- Pair long-running Rust futures with explicit cancellation tokens/handles so Kotlin coroutine cancellation (`CancellationException`) promptly aborts background I/O and frees native memory before `MemoryLimiter` pressure builds.
- Enforce Kotlin `.use { ... }` (`AutoCloseable`) on UniFFI object handles so native Rust arcs do not wait for ART GC finalizers under tight `MemoryLimiter` budgets.

## 4. Trade-Offs & Failure Modes

- **Silent LAN breakage on targetSdk 37 bump**: Legacy apps targeting `< 37` receive an implicit `ACCESS_LOCAL_NETWORK` grant via `INTERNET` (and Android docs explicitly warn **not** to request `ACCESS_LOCAL_NETWORK` prior to targeting SDK 37). Bumping `targetSdk` to `37` immediately flips LAN access to blocked-by-default; Iroh LAN discovery / mDNS will silently time out (TCP) or return `EPERM` (UDP) unless Path A (`FLAG_SHOW_PICKER`) or Path B (`ACCESS_LOCAL_NETWORK` + rationale/reset-counter UX) is wired.
- **Native memory blindness**: Rust allocations (Tokio buffers, SQLite/Iroh caches, WebGPU textures) count toward `MemoryLimiter` RSS/AnonSwap even though ART's Java heap looks small; testing with `adb shell am memory-limiter manual <pid> <MB>` is essential to catch native OOM kills early.
- **JNA overhead vs. direct JNI**: Until UniFFI ships a production direct-JNI backend eliminating `libjnidispatch.so`, JNA remains a required runtime dependency and must be kept updated in lockstep with Android NDK page-size and R8 rules.

## 5. Cross-Platform, Wasm & Android Implications

- **Android 17 (`androidx.webgpu` vs. WebView)**: Heavy 2D/3D rendering should prefer native surfaces (`androidx.webgpu` / `AndroidExternalSurface` or Vulkan/GLES) over WebView to avoid duplicate Chromium renderer memory footprints under Android 17 `MemoryLimiter` caps. Note also that WebView LAN requests inherit the host app's `ACCESS_LOCAL_NETWORK` permission state.
- **Shared Rust core**: Keeping the async boundary coarse-grained lets the exact same `id` Rust crates power desktop (`Super`), browser (`Wasm`), and Android (`Launchpad`) with thin platform adapters.

## 6. Evidence Classification

### Verified Facts

- Android 17 (API 37) enforces `MemoryLimiter` app memory limits across all apps (`REASON_OTHER` + `"MemoryLimiter:AnonSwap"` on 37.0/37.1; `REASON_MEMORY_LIMITER` (`17`) starting in 37.2 QPR2), supports `ProfilingManager` `TRIGGER_TYPE_ANOMALY`, and provides `adb shell am memory-limiter {ignore|manual|status}` ([Android 17 Behavior Changes](https://developer.android.com/about/versions/17/behavior-changes-all)).
- Android 17 also enforces cross-profile loopback blocking, per-app Keystore limits (`50,000` keys for non-system apps targeting API 37+, `ERROR_TOO_MANY_KEYS`), background audio hardening, relative touchpad pointer capture by default, and `StrictMode.detectImplicitUriPermissionGrant()` ahead of Android 18 enforcement ([Android 17 Behavior Changes](https://developer.android.com/about/versions/17/behavior-changes-all)).
- Apps targeting Android 17 (API 37)+ have LAN TCP/UDP and `.local` mDNS blocked by default unless using `NsdManager` `DiscoveryRequest.FLAG_SHOW_PICKER` or declaring/requesting `ACCESS_LOCAL_NETWORK` (`NEARBY_DEVICES` group); NDK TCP blocks report `ANDROID_NETWORK_BLOCKED_REASON_LNP` via `android_getnetworkblockedreason(int sockFd)`, UDP returns `EPERM`, and Android 16's `RESTRICT_LOCAL_NETWORK` / `NEARBY_WIFI_DEVICES` guidance is deprecated ([Android Local Network Permission](https://developer.android.com/privacy-and-security/local-network-permission)).
- UniFFI `0.32` Kotlin bindings require `kotlinx-coroutines-core >= 1.6`, JNA (`>= 5.12.0` minimum; `5.19.1` current on GitHub), and `vm.attach_current_thread_permanently()` on Tokio worker threads (`#[unsafe(export_name = "...")]` on Rust `1.85+`); JNA `5.16.0@aar` crashed with `SIGSEGV` on Android 15 16 KB page-size devices ([UniFFI 0.32 Gradle Guide](https://mozilla.github.io/uniffi-rs/latest/kotlin/gradle.html), [JNA Issue #1647](https://github.com/java-native-access/jna/issues/1647), [java-native-access/jna](https://github.com/java-native-access/jna)).

### Vendor / Project Claims

- Android documentation states that `MemoryLimiter` is expected to have minimal impact on the vast majority of app sessions while catching memory leaks and outliers before system-wide instability ([Android 17 Behavior Changes](https://developer.android.com/about/versions/17/behavior-changes-all)).

### Speculation & Open Prototype Questions

- Benchmarking `androidx.webgpu:1.0.0-alpha06` `HardwareBuffer` zero-copy import against direct Vulkan surfaces on physical API 37 hardware remains an open prototype task.
- Whether UniFFI `0.33+` lands a production direct-JNI backend eliminating `libjnidispatch.so` remains to be tracked upstream.

## 7. Primary Citations

1. [Android Developers: Behavior changes — all apps (Android 17 / API 37)](https://developer.android.com/about/versions/17/behavior-changes-all) — `MemoryLimiter`, `REASON_MEMORY_LIMITER`, `TRIGGER_TYPE_ANOMALY`, `am memory-limiter` CLI, cross-profile loopback, Keystore 50k limit, background audio hardening, touchpad pointer capture, implicit URI grants.
2. [Android Developers: Local network permission (`ACCESS_LOCAL_NETWORK`)](https://developer.android.com/privacy-and-security/local-network-permission) — API 37 enforcement, `FLAG_SHOW_PICKER` vs. runtime permission, split permission model, `android_getnetworkblockedreason`, `EPERM`, WebView inheritance.
3. [The UniFFI User Guide (`0.32`): Integrating with Gradle](https://mozilla.github.io/uniffi-rs/latest/kotlin/gradle.html) — Gradle bindgen, JNA & `kotlinx-coroutines-core` requirements, `attach_current_thread_permanently()` on Tokio workers, Rust `1.85+` `#[unsafe(export_name)]`.
4. [GitHub: `java-native-access/jna`](https://github.com/java-native-access/jna) & [Issue #1647 (Android 15 16 KB page-size crash)](https://github.com/java-native-access/jna/issues/1647) — JNA `5.19.1` availability and `5.16.0@aar` 16 KB `SIGSEGV` root cause.

## Supplemental: Relevance to `developing-today/code`

- **Launchpad (Android)**: Add an API 37 readiness checklist: (1) gate `ACCESS_LOCAL_NETWORK` runtime request strictly on `targetSdk >= 37` (or use `NsdManager` `FLAG_SHOW_PICKER` for single-peer LAN pairing) and surface `ANDROID_NETWORK_BLOCKED_REASON_LNP` / `EPERM` clearly in sync diagnostics, (2) log `ApplicationExitInfo` (`REASON_MEMORY_LIMITER` / `"MemoryLimiter:AnonSwap"`) alongside `ProfilingManager` `TRIGGER_TYPE_ANOMALY`, (3) keep Keystore usage to a single root wrapping key (never per-doc aliases), and (4) pin JNA `5.19.1@aar` with R8 keep rules.
- **`id`**: In Rust FFI crates (`pkgs/id`), attach Tokio worker threads permanently via `JavaVM::attach_current_thread_permanently`, enforce explicit cancellation handles on `#[uniffi::export(async_runtime = "tokio")]` operations, and bound in-memory sync/blob caches so native RSS stays well below Android 17 `MemoryLimiter` ceilings.
- **Super & ROC Arcade**: Pause audio cleanly on Android lifecycle transitions to satisfy background audio hardening, and leverage Android 17's default relative touchpad pointer capture (`POINTER_CAPTURE_MODE_RELATIVE`) for mouse-driven arcade cartridges on tablets/Chromebooks.
- **Fleet**: Add an Android 17 emulator QA step in Fleet CI running `adb shell am memory-limiter manual <pid> <MB>` stress tests and `StrictMode.detectImplicitUriPermissionGrant()` logcat checks before cutting Launchpad releases.
