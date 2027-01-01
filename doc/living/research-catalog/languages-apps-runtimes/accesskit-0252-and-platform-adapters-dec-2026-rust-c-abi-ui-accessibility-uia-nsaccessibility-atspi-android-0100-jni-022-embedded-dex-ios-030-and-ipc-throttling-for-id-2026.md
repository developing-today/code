# AccessKit `0.25.2` & Platform Adapters (Dec 2026): Cross-Platform Rust & C-ABI UI Accessibility (Windows UIA, macOS NSAccessibility, Linux AT-SPI, `accesskit_android 0.10.0` `embedded-dex`/`jni 0.22`, `accesskit_ios 0.3.0`) for `id`, `Xilem`/`Masonry`, `Slint`, `egui` & `GPUI`

- **Status**: Living research catalog entry (`r2`)
- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Program / Tracking Refs**: `Refs #20785`
- **Snapshot Date**: 2027-01-01
- **License Verification**: Core Rust crates `MIT OR Apache-2.0`; repository root SPDX reports `BSD-3-Clause` (verify per-crate license headers via `cargo-deny`) ([AccessKit GitHub](https://github.com/AccessKit/accesskit), [Sharbh AccessKit Dossier](https://github.com/Tantrh/sharbh/blob/main/dossiers/accesskit/README.md))

---

## 1. Executive Summary

Custom GPU-rendered UI toolkits in Rust—including [Linebender `Xilem` / `Masonry`](./linebender-xilem-masonry-040-and-makepad-10-to-20-project-robius-2025-2026-pure-rust-cross-platform-ui-architectures-for-android-wasm-and-desktop-vs-slint-dioxus-and-compose-for-id-2026.md), [`GPUI`](./gpui-030-standalone-and-gpui-kit-100-dec-2026-rust-gpu-ui-blade-graphics-accesskit-vs-dioxus-slint-and-tauri-for-id-and-launchpad-2026.md), [`Slint`](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md), `egui`, and `Bevy`—draw widgets directly on `wgpu`/Skia/Blade surfaces without native OS controls, leaving screen readers and assistive technologies blind unless the toolkit bridges every OS accessibility API individually. **`AccessKit`** solves this once via a Chromium-inspired retained accessibility tree schema (`accesskit` `0.25.2`, Rust 2024 edition) paired with native platform adapters for **Windows UIA**, **macOS NSAccessibility**, **Linux AT-SPI**, **Android**, and **iOS**, plus **`accesskit_c`** (C ABI static/dynamic libraries) and **`accesskit-python`** ([AccessKit GitHub](https://github.com/AccessKit/accesskit), [AccessKit Releases (Dec 2026)](https://github.com/AccessKit/accesskit/releases)).

By **December 2026**, AccessKit's mobile adapters have matured substantially: **`accesskit_android` `0.10.0`** (Dec 6, 2026) supports zero-boilerplate view injection via **`InjectingAdapter` + `embedded-dex`** (and upgraded `jni` to `0.22`), while **`accesskit_ios` `0.3.0`** (Dec 6, 2026) landed key VoiceOver hit-testing and focusable-container fixes. For **`id`** (across desktop, Android, and potential Roc/Zig/C++ host boundaries), AccessKit is the standard accessibility foundation—provided hosts engineer around **streaming-output IPC throttling**, **`Role::PasswordInput` credential masking**, and **`jni` version alignment**.

---

## 2. Architecture & Crate Matrix (Dec 2026)

### 2.1 Retained Tree Schema, Lazy Activation & Incremental `TreeUpdate`

- **Chromium-Derived Canonical Schema (`accesskit`)**: Every UI element or cluster is a `Node` with a stable integer `NodeId`, a semantic `Role` (button, label, text input, `Role::PasswordInput`, etc.), optional attributes, and an `ActionHandler` receiving assistive-tech commands (focus, invoke, text selection) ([AccessKit GitHub](https://github.com/AccessKit/accesskit)).
- **Zero-Serialization Rust/C Fast Path + `serde`**: Rust and C/C++ hosts pass tree structs directly without serialization; other languages can serialize via `serde` (JSON Schema / Protobuf).
- **Retained & Immediate-Mode Compatibility**: Toolkits push incremental **`TreeUpdate`** deltas containing only modified nodes (or a full tree per frame for immediate-mode GUIs like `egui`, as long as `NodeId` values stay stable across frames) ([Matt Campbell on HN](https://news.ycombinator.com/item?id=30813000)).
- **Lazy Activation**: Platform adapters defer tree construction until an OS screen reader or assistive client actually queries the window, keeping idle overhead near zero for 120 fps (`8.33 ms`) desktop and mobile rendering ([Sharbh Dossier](https://github.com/Tantrh/sharbh/blob/main/dossiers/accesskit/README.md)).

### 2.2 December 2026 Release Matrix ([AccessKit Releases](https://github.com/AccessKit/accesskit/releases), [Lib.rs](https://lib.rs/crates/accesskit))

| Crate                    | Verified Version (Late 2026) | Platform / Role                                                 | Notable 2026 Changes                                                                                                  |
| ------------------------ | ---------------------------- | --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| **`accesskit`**          | `0.25.2` (Oct 25, 2026)      | Core schema (`NodeId`, `Role`, `TreeUpdate`)                    | Rust 2024 edition; 43 releases (24 breaking)                                                                          |
| **`accesskit_consumer`** | `0.39.3` (Dec 6, 2026)       | Shared tree-diff & consumer engine                              | Workspace-wide sync target                                                                                            |
| **`accesskit_windows`**  | `0.35.3` (Dec 6, 2026)       | Windows UI Automation (UIA)                                     | Tracks `accesskit_consumer 0.39.3`                                                                                    |
| **`accesskit_macos`**    | `0.27.3` (Dec 6, 2026)       | macOS AppKit `NSAccessibility`                                  | Tracks `accesskit_consumer 0.39.3`                                                                                    |
| **`accesskit_unix`**     | `0.24.2` (Dec 6, 2026)       | Linux/Unix AT-SPI over D-Bus (`accesskit_atspi_common 0.21.2`)  | Tracks `accesskit_consumer 0.39.3`                                                                                    |
| **`accesskit_android`**  | **`0.10.0`** (Dec 6, 2026)   | Android Java Accessibility API (`Adapter` + `InjectingAdapter`) | **Breaking**: bumped `jni` from `0.21` → **`0.22`**                                                                   |
| **`accesskit_ios`**      | **`0.3.0`** (Dec 6, 2026)    | iOS UIKit VoiceOver                                             | Focusable container children (`#873`), a11y-only hit-test (`#862`), public `accessibilityHitTest:withEvent:` (`#888`) |
| **`accesskit_winit`**    | `0.34.3` (Dec 2026)          | Unified `winit` windowing adapter                               | Bundles desktop + mobile platform adapters                                                                            |
| **`accesskit_c`**        | Prebuilt GitHub releases     | C ABI header + static/dynamic libs                              | Lets C/C++/Zig/Roc hosts integrate without Rust toolchain                                                             |

---

## 3. Android (`accesskit_android 0.10.0`) & C-ABI (`accesskit_c`) Deep Dive

### 3.1 Two-Layer Android Architecture (`Adapter` vs. `InjectingAdapter`)

`accesskit_android` exposes two integration tiers ([`accesskit_android` docs via Lib.rs](https://lib.rs/crates/aylis-accesskit-android)):

1. **Low-Level `Adapter`**: Gives full control over application threading, Java↔native JNI glue, and action callbacks—ideal when an app already owns a custom Kotlin/Java `View` subclass (such as a custom `SurfaceView` in `id` Android).
2. **High-Level `InjectingAdapter` + `embedded-dex`**: Injects accessibility support into **any** arbitrary Android `View` without modifying its Java class, by embedding a precompiled **`.dex`** bytecode blob directly inside the native Rust library (enabled via the `embedded-dex` Cargo feature).

### 3.2 `accesskit_c` for Non-Rust / Mixed-Language Hosts

AccessKit ships pre-built **`accesskit_c`** packages containing a C header plus static and dynamic libraries ([ImGui #5833](https://github.com/ocornut/imgui/issues/5833)). For **Roc** or **Zig** UI hosts in `developing-today/code`, `accesskit_c` provides a clean C-ABI boundary that can be verified alongside other DLL interfaces (see [ABI Cafe & `libabigail` C-ABI Verification](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)).

---

## 4. Failure Modes, Security Boundaries & Operational Gotchas

1. **Streaming-Output IPC Saturation**: High-frequency terminal PTY output, live logs, or LLM token streaming can flood Linux AT-SPI (D-Bus) or Windows UIA IPC if every token pushes a `TreeUpdate`. Hosts must **throttle and coalesce `TreeUpdate` batches (~10–30 Hz)** during high-churn streaming ([Sharbh Dossier](https://github.com/Tantrh/sharbh/blob/main/dossiers/accesskit/README.md)).
2. **Credential Leakage Over Local Assistive IPC**: Local OS accessibility APIs (UIA, AT-SPI, NSAccessibility) are readable by screen readers and local automation agents. Password, passphrase, and API-key inputs **must** explicitly carry **`Role::PasswordInput`** to prevent accidental vocalization or cleartext exposure.
3. **Rapid Breaking-Release Cadence & `jni 0.22` Collision Risk**: Core `accesskit` has had **24 breaking releases out of 43** ([Lib.rs](https://lib.rs/crates/accesskit)), and `accesskit_android 0.10.0` jumped to **`jni 0.22`**. In Android Rust workspaces combining `accesskit_android` with `uniffi` or custom JNI crates still on `jni 0.21`, duplicate `jni` crate versions can break type-level `JNIEnv` sharing unless versions are aligned.
4. **Legacy Android 9 Compatibility**: Community forks (e.g., `aylis-accesskit-android` `0.9.1`, Nov 2026) documented Android 9-and-earlier edge cases in `accesskit_android`; if `id` targets older API levels, test TalkBack traversal explicitly on legacy Android emulators.
5. **License Metadata Drift**: GitHub's repo-root SPDX detector reports `BSD-3-Clause` while individual Rust crates declare `MIT OR Apache-2.0`; pin and audit per-crate licenses with `cargo-deny`.

---

## 5. Concrete Relevance to `id`, Launchpad & Roc UI Tooling

1. **Standardize on AccessKit for Any Pure-Rust Custom-Rendered UI in `id`**: Whether `id` desktop/mobile evaluates [`Masonry`/`Xilem`](./linebender-xilem-masonry-040-and-makepad-10-to-20-project-robius-2025-2026-pure-rust-cross-platform-ui-architectures-for-android-wasm-and-desktop-vs-slint-dioxus-and-compose-for-id-2026.md), [`Slint`](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md), or [`GPUI`](./gpui-030-standalone-and-gpui-kit-100-dec-2026-rust-gpu-ui-blade-graphics-accesskit-vs-dioxus-slint-and-tauri-for-id-and-launchpad-2026.md), AccessKit `0.25.x` + `accesskit_winit 0.34.x` provides a single shared accessibility architecture across Windows, macOS, Linux, Android, and iOS—leaving [Compose Multiplatform](./compose-multiplatform-113-and-kotlin-25-wasm-vs-dioxus-08-and-slint-118-for-id-android-2026.md) or [Dioxus](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md) as the primary alternatives when native Android Views or DOM semantics are preferred.
2. **Enforce Three Mandatory Host Invariants**:
   - Coalesce streaming/log `TreeUpdate` emissions at **10–30 Hz** so AT-SPI/UIA never stalls the 120 fps render loop.
   - Audit every secret/token/passphrase widget for `Role::PasswordInput`.
   - On Android, prefer the low-level `Adapter` when integrating into an existing Kotlin `SurfaceView` (avoiding `embedded-dex` reflection/classloader surprises) and align `jni` crate versions across the Cargo workspace.

---

## 6. Related Entries in This Catalog

- [Linebender `Xilem` / `Masonry 0.4.0` & `Makepad` `1.0`–`2.0` / Project Robius](./linebender-xilem-masonry-040-and-makepad-10-to-20-project-robius-2025-2026-pure-rust-cross-platform-ui-architectures-for-android-wasm-and-desktop-vs-slint-dioxus-and-compose-for-id-2026.md)
- [`GPUI` `0.3.0` Standalone & `gpui-kit` `1.0.0` (Dec 2026) vs. Dioxus, Slint & Tauri](./gpui-030-standalone-and-gpui-kit-100-dec-2026-rust-gpu-ui-blade-graphics-accesskit-vs-dioxus-slint-and-tauri-for-id-and-launchpad-2026.md)
- [`Slint` `1.16`–`1.18` (2026): `wgpu` 30, Vello Renderer, Wasm & Android Insets](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
- [`Dioxus` `0.7`–`0.8-alpha` (2025–2026): Subsecond Hot-Patching, Blitz & Android 16 KB](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
- [Compose Multiplatform `1.13` & Kotlin `2.5` Wasm vs. Dioxus & Slint](./compose-multiplatform-113-and-kotlin-25-wasm-vs-dioxus-08-and-slint-118-for-id-android-2026.md)
- [ABI Cafe & `libabigail` `abidiff` Cross-Compiler C-ABI Verification for Rust, Zig & Roc](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)

## 7. Primary Sources

- Official AccessKit Project — [`AccessKit/accesskit` GitHub Repository](https://github.com/AccessKit/accesskit), [AccessKit Official Site](https://accesskit.dev/), [AccessKit GitHub Releases (`accesskit_android 0.10.0`, `accesskit_ios 0.3.0`, `accesskit_consumer 0.39.3`, Dec 2026)](https://github.com/AccessKit/accesskit/releases), and [`accesskit` `0.25.2` on Lib.rs](https://lib.rs/crates/accesskit).
- Platform & Ecosystem References — [`accesskit_android` Two-Layer `Adapter`/`InjectingAdapter` & `embedded-dex` Docs via Lib.rs](https://lib.rs/crates/aylis-accesskit-android), [Sharbh AccessKit Technical Dossier (Dec 2026)](https://github.com/Tantrh/sharbh/blob/main/dossiers/accesskit/README.md), [Matt Campbell Design Note on Immediate-Mode `NodeId` Stability (HN)](https://news.ycombinator.com/item?id=30813000), and [`accesskit_c` Prebuilt C-API Reference (ImGui #5833)](https://github.com/ocornut/imgui/issues/5833).
