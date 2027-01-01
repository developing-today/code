# `winit` `0.31.0-beta.5` (Dec 2026): Modular Per-Platform Crate Split, `dyn Window`, Non-Generic `user_wake_up`, Unified Pointer Events, Android Activity/IME Gaps & `wingy` Fork for `id` & ROC Arcade (2026)

- **Category**: Languages, Apps & Runtimes — Rust Windowing, Cross-Platform Event Loops & Android/Wasm Host ABI
- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Primary Targets**: [`rust-windowing/winit` `0.31.0-beta.5`](https://lib.rs/crates/winit) (Apache-2.0), [`winit` Releases](https://github.com/rust-windowing/winit/releases), [`winit` 0.31.0 Milestone](https://github.com/rust-windowing/winit/milestone/18), [`linebender/xilem#1874` Winit 0.31 Migration](https://github.com/linebender/xilem/issues/1874), [`wingy-android` `0.31.2`](https://lib.rs/crates/wingy-android)
- **Related Catalog Articles**:
  - [AccessKit 0.25.2 & Platform Adapters (Android 0.10.0, JNI 0.22, iOS 0.3.0)](./accesskit-0252-and-platform-adapters-dec-2026-rust-c-abi-ui-accessibility-uia-nsaccessibility-atspi-android-0100-jni-022-embedded-dex-ios-030-and-ipc-throttling-for-id-2026.md)
  - [Linebender Xilem/Masonry 0.4.0 & Makepad/Project Robius Pure-Rust UI](./linebender-xilem-masonry-040-and-makepad-10-to-20-project-robius-2025-2026-pure-rust-cross-platform-ui-architectures-for-android-wasm-and-desktop-vs-slint-dioxus-and-compose-for-id-2026.md)
  - [Linebender Vello Sparse Strips (`vello_cpu` 0.5.0, `vello_gpu` & `fearless_simd`)](./linebender-vello-sparse-strips-vello-cpu-050-vello-gpu-hybrid-and-fearless-simd-2025-2026-wasm128-no-std-and-android-2d-rendering-for-id-and-launchpad-2026.md)
  - [HarfRust 0.16.2, Fontations/Skrifa 0.5.0 & Parley vs. `cosmic-text`](./harfrust-0162-fontations-skrifa-050-and-parley-vs-cosmic-text-and-harfbuzz-152-rust-text-stack-for-id-launchpad-android-and-wasm-2026.md)
  - [Slint 1.16–1.18 (`wgpu` 30, Vello, Wasm & Android Insets)](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
  - [Dioxus 0.7–0.8 Alpha (Subsecond, Blitz, Wasm & Android 16KB)](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
  - [GPUI 0.3.0 Standalone & `gpui-kit` 1.0.0](./gpui-030-standalone-and-gpui-kit-100-dec-2026-rust-gpu-ui-blade-graphics-accesskit-vs-dioxus-slint-and-tauri-for-id-and-launchpad-2026.md)
  - [Compose Multiplatform 1.13 & Kotlin 2.5 Wasm vs. Dioxus & Slint](./compose-multiplatform-113-and-kotlin-25-wasm-vs-dioxus-08-and-slint-118-for-id-android-2026.md)
- **Program Refs**: `Refs #20785`
- **Last Researched**: 2027-01-01

---

## 1. Executive Summary

**`winit`** is the de facto low-level cross-platform windowing and event-loop foundation for the Rust GUI and game ecosystem (#7 in GUI on Lib.rs, ~9.5M downloads/month, 6,694 dependent crates, Apache-2.0, Rust 2024 edition, MSRV `1.88`) ([Lib.rs `winit`](https://lib.rs/crates/winit)). Across a year-long beta cycle culminating in **`winit 0.31.0-beta.5` (December 8, 2026)**, the maintainers executed the largest architectural refactor in `winit`'s history:

1. **Modular Per-Platform Crate Split**: `winit` is decomposed into `winit-core`, `winit-common`, and 8 dedicated backend crates (`winit-android`, `winit-appkit`, `winit-uikit`, `winit-wayland`, `winit-x11`, `winit-win32`, `winit-web`, `winit-orbital`) ([crates.io dependencies](https://crates.io/crates/winit/0.31.0-beta.2/dependencies), [`winit/Cargo.toml`](https://github.com/rust-windowing/winit/blob/master/Cargo.toml)).
2. **Trait-Object Core (`dyn Window` & `dyn ActiveEventLoop`)**: Replaces concrete enum-wrapped handles with `dyn Window` and `dyn ActiveEventLoop`, enabling backend-agnostic middleware crates ([`linebender/xilem#1874`](https://github.com/linebender/xilem/issues/1874)).
3. **Non-Generic `ApplicationHandler` (`user_wake_up`)**: Removes the generic user-event type `T` from `ApplicationHandler<T>` and `EventLoopProxy<T>` (`send_event` → `wake_up`, `user_event` → `user_wake_up`), pushing typed async event queues outside `winit` ([`xilem#1874`](https://github.com/linebender/xilem/issues/1874)).
4. **Unified Pointer Events**: Replaces legacy mouse/cursor events (`CursorMoved`, `MouseInput`) with `PointerMoved`, `PointerEntered`, `PointerLeft`, and `PointerButton` carrying `primary` and `position` fields across mouse, touch, and stylus ([`winit` releases](https://github.com/rust-windowing/winit/releases)).

For **`id`** (Android + desktop + Wasm) and **ROC Arcade**, `winit 0.31` is a major step forward on desktop and WebAssembly, but **Android remains its sharpest production risk**: unresolved milestone `0.31.0` issues around Activity recreation (`#3325`), Back-button keycodes (`#2304`), safe-area insets (`#3910`), and Android IME have already forced downstream Rust UI frameworks (such as Glory's **`wingy-android` `0.31.2`**) to maintain patched forks ([`winit` milestone 18](https://github.com/rust-windowing/winit/milestone/18), [Lib.rs `wingy-android`](https://lib.rs/crates/wingy-android)).

---

## 2. Architecture & 0.31 Breaking Changes

### 2.1 Modular Workspace & Dependency Topology

`winit 0.31.0-beta.5` replaces the single monolithic crate with exact-pinned workspace members (`=0.31.0-beta.5`):

- **Core & Shared**: `winit-core` (public traits, event enums, `raw-window-handle ^0.6`, `dpi`, `cursor-icon`, `smol_str 0.3`), `winit-common` (shared Unix/XKB helpers over `rustix 1.0`).
- **Platform Backends**: `winit-wayland` (optional, switches from `ahash` to `foldhash`), `winit-x11` (optional), `winit-win32`, `winit-appkit` (macOS), `winit-uikit` (iOS/tvOS/visionOS), `winit-web` (Wasm), `winit-android` (`android-activity = "0.6.1"`, `ndk = "0.9"`), and `winit-orbital` (Redox OS, nightly-only) ([crates.io](https://crates.io/crates/winit/0.31.0-beta.2/dependencies), [`winit/Cargo.toml`](https://github.com/rust-windowing/winit/blob/master/Cargo.toml)).

### 2.2 Trait-Object Handles & Non-Generic Wake-Up Loop

As tracked in Linebender's Xilem migration ([`linebender/xilem#1874`](https://github.com/linebender/xilem/issues/1874)):

- **`dyn Window` & `dyn ActiveEventLoop`**: Middleware crates (such as `accesskit_winit`, `egui-winit`, and `Masonry`) can now target `winit-core` traits without monomorphizing across every platform backend.
- **No Generic User Events**: `ApplicationHandler` drops its generic `<T>` parameter; background threads wake the UI loop via `EventLoopProxy::wake_up()`, triggering `ApplicationHandler::user_wake_up()`, while the application drains its own MPSC/ring-buffer channel. This eliminates the long-standing friction where `AccessKit` and app frameworks fought over who owned `EventLoop<UserEvent>`.
- **Explicit Platform Run Traits**: `EventLoopExtRegister::register_app` makes Web/Wasm non-blocking event-loop registration explicit, and `EventLoopExtNeverReturn::run_app_never_return` models iOS UIKit's non-returning `UIApplicationMain` cleanly ([`winit` releases](https://github.com/rust-windowing/winit/releases)).

### 2.3 Unified Pointer Events & Platform Hardening

- **Pointer Unification**: `CursorMoved` → `PointerMoved`, `CursorEntered` → `PointerEntered`, `CursorLeft` → `PointerLeft`, `MouseInput` → `PointerButton`; every `PointerEvent` carries `position` and a `primary` boolean for multi-touch filtering, and `PointerMoved` is no longer redundantly emitted right after `PointerEntered` ([`winit` releases](https://github.com/rust-windowing/winit/releases)).
- **IME & Desktop Fixes**: Adds `Ime::DeleteSurrounding`; fixes macOS UTF-16→UTF-8 emoji preedit panics, macOS Character Viewer commits, and stuck IME disable requests; fixes Windows `WM_INPUTLANGCHANGE` freezes, `GetDC` HDC leaks, and RGBA→BGRA icon mutation; fixes X11 panics on missing XInput/XRandR/XKB (returning `NotSupported`) and QEMU/VMware/SPICE emulated tablet misclassification ([`winit` releases](https://github.com/rust-windowing/winit/releases)).

---

## 3. Android Reality Check & the `wingy` Fork

| Concern                     | `winit-android` (`0.31.0-beta.5`)                                                                   | `wingy-android` (`0.31.2`, Nov 2026 fork)                        | Native AndroidX / Compose / Kotlin Shell            |
| :-------------------------- | :-------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------- | :-------------------------------------------------- |
| **Android Binding Layer**   | `android-activity 0.6.1` (`game-activity` or `native-activity`) + `ndk 0.9`                         | Same `winit 0.31.0-beta.4` baseline + maintained Android patches | First-class `ComponentActivity` / Jetpack Compose   |
| **Activity Recreation**     | Open bug (`#3325` `RecreationAttempt` on Activity reopen)                                           | Explicitly patched for Activity recreation                       | Native `SavedStateHandle` / lifecycle               |
| **IME & Soft Keyboard**     | Partial (`Ime::DeleteSurrounding` added; ongoing Android IME gaps)                                  | Maintained Android/UIKit IME patches                             | Full `InputConnection`, autofill, Gboard rich input |
| **Back Button & Safe Area** | Open milestone issues (`#2304` Back key, `#3910` safe area parity)                                  | Tracked downstream                                               | Predictive Back Gesture + `WindowInsets`            |
| **MSRV Policy**             | `1.88` (`min(sid, stable - 3)`), but **Android explicitly exempted** (uncaptured in Cargo metadata) | Rust 2024                                                        | N/A (UniFFI/JNI Rust core)                          |

_Sources_: [`winit/Cargo.toml`](https://github.com/rust-windowing/winit/blob/master/Cargo.toml), [`winit` milestone 18](https://github.com/rust-windowing/winit/milestone/18), [Lib.rs `winit`](https://lib.rs/crates/winit), [Lib.rs `wingy-android`](https://lib.rs/crates/wingy-android).

---

## 4. Ecosystem Ripple & Failure Modes

1. **Coordinated Downstream Breakage**: Because `0.31` simultaneously changes `Window` → `dyn Window`, removes generic user events, and renames pointer events, every downstream integration (`accesskit_winit`, `xilem`, `masonry`, `egui-winit`, `bevy_winit`, `slint`) must upgrade in lockstep—creating a protracted beta window (`beta.2` Nov 2025 → `beta.5` Dec 2026, over 12 months in beta) ([`xilem#1874`](https://github.com/linebender/xilem/issues/1874), [Lib.rs `winit`](https://lib.rs/crates/winit)).
2. **No Built-In VSync / Frame Pacing**: Issue `#2412` (VSync source / frame pacing across AppKit/Win32/X11) remains open in the `0.31.0` milestone, leaving games and UI engines to coordinate `request_redraw()` and presentation timing via `wgpu` surface acquire or platform display links ([`winit` milestone 18](https://github.com/rust-windowing/winit/milestone/18), [GoGPU ADR](https://dev.to/kolkov/gogpu-790k-lines-of-pure-go-multi-window-gpu-apps-dxil-compiler-and-why-we-dont-need-cgo-3i94)).
3. **Unix FD Polling Still External**: Registering external file descriptors (e.g., `iroh` sockets or Wayland/Linux IPC) directly into `winit`'s Unix poll loop (`#3592`) remains open, reinforcing the pattern of running network/Tokio runtimes on dedicated threads and calling `EventLoopProxy::wake_up()` ([`winit` milestone 18](https://github.com/rust-windowing/winit/milestone/18)).
4. **vs. `SDL3`**: Both `winit` and `SDL3` wrap the same irreducible Android NDK activity layer ([Sparkles Android research](https://sparkles-docs.pages.dev/research/window-system-integration/os-apis/android/)), but `SDL3` ships mature gamepad/haptics/audio/IME support out of the box (at the cost of a C dependency), whereas `winit` stays strictly scoped to windowing + input in pure Rust.

---

## 5. Concrete Relevance to Our Projects (`id`, ROC Arcade, Launchpad)

- **Adopt the `wake_up()` + External Channel Pattern Now**: For `id` and ROC Arcade's Rust host, decouple background `iroh`/Tokio/Roc events into a lock-free channel and use `EventLoopProxy::wake_up()` strictly as a doorbell—making future `winit 0.31` and `accesskit_winit` upgrades seamless while avoiding user-event type conflicts.
- **Android Architecture Boundary for `id`**: Do **not** rely on raw `winit-android` for text-heavy, IME-intensive, predictive-back Android UI in `id` while `#3325`, `#2304`, and `#3910` remain open. Keep Android's UI shell in **Kotlin / Jetpack Compose** (or a framework with proven Android inset/IME handling like Slint/Compose) calling a Rust core via UniFFI/JNI, reserving `winit-android` (`game-activity`) strictly for canvas/game-centric **ROC Arcade** viewports where fullscreen rendering + gamepad input dominate.
- **Pin Exact `winit` + `accesskit_winit` Versions in Nix/Cargo**: Because `winit 0.31` has spent >12 months in beta and requires lockstep `accesskit_winit` + `wgpu` alignment, track `0.31.0` GA rather than shipping production `id` releases on `0.31.0-beta.x`.

---

## 6. Fact / Claim / Speculation Separation

- **Verified Facts**: `winit 0.31.0-beta.5` release date (Dec 8, 2026), Apache-2.0 license, Rust 2024 edition, MSRV `1.88` with documented Android exception, modular crate split (`winit-core`, `winit-android`, `winit-wayland`, `winit-web`, etc.), `android-activity = "0.6.1"` / `ndk = "0.9"`, `dyn Window` / `dyn ActiveEventLoop` / `user_wake_up` / `PointerMoved` / `Ime::DeleteSurrounding` changes, open milestone `0.31.0` issues (`#3325`, `#2304`, `#3910`, `#2412`, `#3592`), and the `wingy-android` `0.31.2` fork ([Lib.rs `winit`](https://lib.rs/crates/winit), [`winit` releases](https://github.com/rust-windowing/winit/releases), [`xilem#1874`](https://github.com/linebender/xilem/issues/1874), [`winit` milestone 18](https://github.com/rust-windowing/winit/milestone/18), [Lib.rs `wingy-android`](https://lib.rs/crates/wingy-android)).
- **Ecosystem Observations**: Multi-month downstream coordination lag across Linebender (`xilem`), `accesskit_winit`, and `wingy`.
- **Architectural Recommendation**: Splitting `id` (Kotlin/Compose Android shell + Rust core) from ROC Arcade (canvas/game `winit` or `SDL3` host) and using external channels + `wake_up()`.

---

## 7. Primary Citations & Links

1. [Lib.rs — `winit` `0.31.0-beta.5` (Dec 8, 2026, MSRV Policy & Crate Tree)](https://lib.rs/crates/winit)
2. [`rust-windowing/winit` — GitHub Releases & Changelogs](https://github.com/rust-windowing/winit/releases)
3. [`rust-windowing/winit` — `Cargo.toml` (`winit-android`, `android-activity 0.6.1`, `ndk 0.9`)](https://github.com/rust-windowing/winit/blob/master/Cargo.toml)
4. [`rust-windowing/winit` — Version 0.31.0 Milestone (Open Android, VSync & Polling Issues)](https://github.com/rust-windowing/winit/milestone/18)
5. [`linebender/xilem#1874` — Tracking Issue for Switching to Winit 0.31 (Nov 25, 2026)](https://github.com/linebender/xilem/issues/1874)
6. [crates.io — `winit` `0.31.0-beta.2` Modular Dependencies](https://crates.io/crates/winit/0.31.0-beta.2/dependencies)
7. [Lib.rs — `wingy-android` `0.31.2` (Nov 22, 2026 Android Activity/IME Fork)](https://lib.rs/crates/wingy-android)
8. [Sparkles Window System Integration Research — Android NDK Native Activity Layer (Jun 2026)](https://sparkles-docs.pages.dev/research/window-system-integration/os-apis/android/)
