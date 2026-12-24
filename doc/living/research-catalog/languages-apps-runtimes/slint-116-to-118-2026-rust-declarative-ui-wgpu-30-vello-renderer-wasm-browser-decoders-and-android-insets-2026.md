# Slint (`1.16`–`1.18`, 2026): Compiled Rust Declarative UI, `WGPU 30` & `Vello` Renderers, Wasm Browser Decoders, and Android/iOS Hardening

- **Status**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [slint-118-wgpu-and-vello-vs-dioxus-08-for-id-and-embedded.md](./slint-118-wgpu-and-vello-vs-dioxus-08-for-id-and-embedded.md)
  - [android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [../games-and-engines/bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md](../games-and-engines/bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)

## 1. Architecture & 2026 Milestones (`1.16` -> `1.18`)

**Slint** is a compiled declarative UI toolkit written in Rust with first-class Rust, C++, Python, and JS bindings, compiling `.slint` markup at build time into zero-WebView native UI across Desktop, Mobile (Android/iOS), WebAssembly, LinuxKMS, and `no_std` microcontrollers ([Slint 1.16 Release Blog, Apr 2026](https://slint.dev/blog/slint-1.16-released); [Slint 1.18 CHANGELOG, Sep 2026](https://gitlab.futo.org/fcast/slint/-/blob/fcast/1.18/CHANGELOG.md)).

Key verified additions across **`1.16`** (April 16, 2026) through **`1.18`** (September 2026):

- **GPU & Next-Gen Renderers (`WGPU 30` + `Vello`)**:
  - `1.16` shipped `FemtoVGWGPURenderer` (allowing Slint UIs to embed directly inside existing WGPU apps such as **Bevy** games) and `LinuxKMS` WGPU rendering (Skia & FemtoVG without X11/Wayland) ([Slint 1.16 Release Blog](https://slint.dev/blog/slint-1.16-released)).
  - `1.18` upgraded `FemtoVG WGPU` to **`WGPU 30`** with **WebAssembly WebGPU + WebGL fallback**, and introduced an experimental **`Vello` GPU 2D renderer** (`renderer-vello`, selectable via `SLINT_BACKEND=winit-vello` or `linuxkms-vello`) ([Slint 1.18 CHANGELOG](https://gitlab.futo.org/fcast/slint/-/blob/fcast/1.18/CHANGELOG.md)).
- **UI Primitives & Text**: `1.16` added declarative `KeyBinding` (`@keys(Control+S)`), NLnet-funded `StyledText` + `@markdown(...)`, `ScaleRotateGestureHandler` multi-touch pinch/rotate, `swash` glyph rasterization (FemtoVG/Software), `Fluent` as the default cross-platform style, and `no_std` software `Path` rendering (`software-renderer-path`). `1.18` added frameless `WindowMoveArea` + `window-title-bar` accessible roles and opaque-element occlusion culling in the software renderer.
- **WebAssembly Binary-Size Overhaul (`1.18`)**: Delegated image decoding directly to the browser (dropping bundled Rust image decoders; dropping compressed `.svgz` on web), stripped unused CJK/script line-breaking dictionaries, subsetted the embedded fallback font, and fixed Safari iOS first-touch canvas freezes ([Slint 1.18 CHANGELOG](https://gitlab.futo.org/fcast/slint/-/blob/fcast/1.18/CHANGELOG.md)).
- **Mobile (`Android` & `iOS 27`)**: `1.18` fixed Android 14+ `Key.Back` handling, display-cutout safe-area insets, virtual-keyboard key repeat / selection-handle positioning (`#12630`), and event-loop redraw wakeups (`#12687`), while migrating iOS apps to the mandatory iOS 27 `UIScene` lifecycle ([Slint 1.18 CHANGELOG](https://gitlab.futo.org/fcast/slint/-/blob/fcast/1.18/CHANGELOG.md)).

## 2. Design Trade-Offs & Failure Modes

- **Strengths**: True native zero-WebView rendering from `no_std` MCUs (`ESP32` / `LinuxKMS`) up to Desktop, Android, iOS, and WebGPU Wasm; direct WGPU embedding inside Bevy/custom GPU hosts; compile-time type-checked `.slint` bindings.
- **Failure Modes & Constraints**:
  1. **Licensing Model**: Slint uses a dual GPLv3 / Royalty-Free Desktop-Mobile-Web / Commercial Embedded license—closed-source embedded/MCU products require a commercial license, whereas open-source GPLv3 or qualifying desktop/mobile/web apps are free.
  2. **Rich Text Limitations**: `StyledText` + `@markdown(...)` (`1.16`) is explicitly a _first step_ toward rich text—not a replacement for ProseMirror/web DOM editing in `id`.
  3. **Custom DSL Learning Curve**: Maintaining `.slint` files plus Rust bridge callbacks is cleaner than HTML/CSS hacks for dashboards/kiosks, but less familiar to web-first contributors than JSX/RSX.

## 3. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: `1.16.0` (Apr 16, 2026) and `1.18` (Sep 2026) changelog entries (`KeyBinding`, `StyledText`/`@markdown`, `ScaleRotateGestureHandler`, `FemtoVGWGPURenderer`, `WGPU 30` WebGPU/WebGL fallback, `renderer-vello`, browser image decoding & font subsetting in Wasm, Android 14+ `Key.Back`/cutout/redraw fixes, iOS 27 `UIScene`).
- **Project Claims**: "Significantly reducing the size of wasm binaries" in `1.18` is qualitative in the changelog; exact compressed `.wasm` delta should be measured on a representative dashboard app.
- **Speculation / Open Questions**: Whether `Vello` will supersede `FemtoVG` and `Skia` as Slint's unified high-DPI GPU renderer in 2027.

## 4. Relevance to `ROC Arcade`, `Launchpad`, and Homelab Embedded UIs

- **WGPU Overlay & Kiosk/Embedded Fit**: `FemtoVGWGPURenderer` + `LinuxKMS` WGPU + `no_std` software rendering make Slint `1.18` a top candidate for **embedded homelab rack displays**, **LinuxKMS arcade cabinet frontends** (zero X11/Wayland/WebView!), and HUD overlays embedded directly inside WGPU hosts.
- **Next Step**: Compare Slint `1.18` (`WGPU 30` / `Vello` / `LinuxKMS`) against Dioxus `0.8` for embedded/kiosk and companion UIs in [slint-118-wgpu-and-vello-vs-dioxus-08-for-id-and-embedded.md](./slint-118-wgpu-and-vello-vs-dioxus-08-for-id-and-embedded.md).
