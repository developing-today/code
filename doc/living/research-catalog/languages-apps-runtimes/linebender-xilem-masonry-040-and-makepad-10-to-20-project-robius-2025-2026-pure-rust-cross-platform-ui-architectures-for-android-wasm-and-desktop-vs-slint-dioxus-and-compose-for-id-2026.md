# Linebender Xilem & Masonry (0.4.0) and Makepad (v1.0 → v2.0 Splash) + Project Robius / Robrix (2025–2026): Pure-Rust Cross-Platform UI Architectures for Android, Wasm, and Desktop vs. Slint, Dioxus, and Compose Multiplatform

- **Status**: Living research catalog entry (`r2`)
- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Program / Tracking Refs**: `Refs #20785`
- **Snapshot Date**: 2026-12-31
- **License Verification**: Linebender `Xilem` / `Masonry` (`Apache-2.0`), `Makepad` (`MIT`), Project Robius / `Robrix` / `robius-android-env` / `robius-push-gateway` (`MIT`)

## 1. Executive Summary

By late 2026, the pure-Rust cross-platform UI landscape has bifurcated into two sharply contrasting architectural philosophies—both directly relevant to **`id`**, **Launchpad**, and **Super**'s Android, desktop, and WebAssembly client strategy:

1. **Linebender `Xilem` & `Masonry` (`0.4.0`, Apache-2.0)** represent the **modular, standards-convergent Rust UI stack**. Rather than owning every layer, Linebender splits a statically typed reactive view tree (`xilem_core` / `xilem_masonry` / `xilem_web`) from a retained widget tree (`masonry_core` / `masonry`) and decouples rendering behind the new `0.4.0` **`imaging` painter abstraction** (swapping between [Vello Sparse Strips (`vello_cpu` / `vello_gpu`)](./linebender-vello-sparse-strips-vello-cpu-050-vello-gpu-hybrid-and-fearless-simd-2025-2026-wasm128-no-std-and-android-2d-rendering-for-id-and-launchpad-2026.md) and [Skia](./google-skia-graphite-and-rust-migration-2025-2026-dawn-webgpu-backend-fontations-skrifa-android-18-rust-png-codec-graphics-cves-and-vs-vello-impeller-for-id-and-launchpad-2026.md)), while anchoring text and accessibility on the ecosystem's shared lower-half crates ([Parley + Fontique + HarfRust + Skrifa](./harfrust-0162-fontations-skrifa-050-and-parley-vs-cosmic-text-and-harfbuzz-152-rust-text-stack-for-id-launchpad-android-and-wasm-2026.md) and `AccessKit 0.24`).
2. **`Makepad` (`v1.0` May 2025 → `v2.0` dev branch 2026, MIT) + Project Robius (`Robrix`, MIT)** represent the **vertically integrated, zero-external-UI-dependency GPU stack**. `Makepad` deliberately bypasses `wgpu`, `winit`, and `taffy`, compiling Rust-embedded SDF fragment shaders directly to Metal, DX11, OpenGL/GLES, and WebGL2, pairing Eric Lengyel's **GPU Slug** curve-winding text renderer with a `rustybuzz` raster/SDF atlas, and introducing **`Splash` (`script_mod!` / `makepad-script`)** in `v2.0` for **single-digit-millisecond hot reload of UI layouts and shaders directly from `.rs` files without invoking `rustc`**. Paired with **Project Robius** (`robius`, `robius-android-env`, `robius-packaging-commands`, and `robius-push-gateway` on Cloudflare Workers), `Robrix` proves a pure-Rust multi-platform Matrix client can ship across desktop, iOS, and Android—while also exposing the real lifecycle and packaging friction of pure-Rust Android UI vs. [Kotlin/Compose + UniFFI hybrids](./compose-multiplatform-113-and-kotlin-25-wasm-vs-dioxus-08-and-slint-118-for-id-android-2026.md).

---

## 2. Linebender `Xilem` & `Masonry` (`0.4.0`) Deep Dive

### 2.1 Architecture: Statically Typed View Tree + Retained Widget Tree

- **Workspace Split**: The [`linebender/xilem`](https://github.com/linebender/xilem/blob/main/Cargo.toml) repository cleanly separates:
  - **Reactive View Layer (`xilem_core`, `xilem_masonry`, `xilem_web`)**: `xilem_core::View` is a lightweight, short-lived, statically typed description parameterized by `(State, Action, Context)` with associated types `Element: ViewElement` and `ViewState` and `build`/`rebuild` methods. Sequences of views are typed as nested tuples implementing `ViewSequence`, enabling statically monomorphized tree diffing with zero heap allocation or dynamic dispatch on unchanged subtrees via `memoize` ([Rust UI Ecosystem Survey 2025–2026](https://github.com/anomalyco/rune/blob/dev/research/02-rust-ui-ecosystem.md), [LinuxLinks Xilem overview](https://www.linuxlinks.com/xilem-cross-platform-rust-ui-framework/)).
  - **Retained Widget Layer (`masonry_core`, `masonry`, `masonry_winit`, `masonry_imaging`, `masonry_testing`)**: `masonry_core::core::Widget` instances live in `WidgetPod`s addressed by generational `WidgetId(NonZeroU64)` handles and execute an explicit 10-pass lifecycle: `on_pointer_event`, `on_text_event`, `on_access_event`, `on_anim_frame`, `update`, `measure`, `layout`, `compose`, `paint`, and `accessibility`.
- **Separate `compose` Pass**: Splitting `compose` from `measure` + `layout` allows scroll offsets and transforms to reposition subtrees without re-running layout—directly addressing a classic UI frame-budget bottleneck.
- **Renderer Decoupling (`imaging` in `0.4.0`)**: Rather than hardcoding compute-shader Vello (which hit mobile Adreno/Mali driver limits and lacked WebGL2 support), `Masonry 0.4.0` introduced the **`imaging` painter abstraction** (`masonry::imaging::Painter`), letting apps target `imaging_vello`, `imaging_vello_hybrid` (renamed `vello_gpu` in Oct 2026), `imaging_vello_cpu`, or `imaging_skia` ([Linebender Dec 2025 / Jan 2026 update](https://linebender.org/blog/tmil-24/), [Context7 Xilem docs](https://context7.com/linebender/xilem)).
- **Accessibility & Headless Testing**: First-class `AccessKit 0.24` integration requires every widget to implement `accessibility(...)` directly alongside `paint(...)`. `masonry_testing` provides a deterministic headless harness that drives pointer, text, and accessibility events and asserts rendered snapshots in CI without a live display server.
- **Governance & Known Limitations (2026)**:
  - In Q1 2026, core Linebender authors Raph Levien and Daniel McNab joined Canva while continuing open-source stewardship of the stack ([Rust UI Ecosystem Survey](https://github.com/anomalyco/rune/blob/dev/research/02-rust-ui-ecosystem.md)).
  - **Failure Modes / Trade-offs**: Deeply nested `ViewSequence` tuple types can trigger verbose multi-screen `rustc` type errors when `ViewMarker` or `Action` types mismatch; declarative spring/layout-transition animations are not yet built in (`on_anim_frame` requires manual per-frame nanosecond delta stepping); and native Android examples still inherit `winit`/`android-activity` single-Activity lifecycle constraints.

---

## 3. `Makepad` (`v1.0` → `v2.0` `Splash`) & Project Robius Deep Dive

### 3.1 `Makepad` Architecture: Zero-Dependency GPU Stack & Millisecond Hot Reload

- **Author & License**: Rik Arends; **MIT License** ([`makepad/makepad`](https://www.trackawesomelist.com/rust-unofficial/awesome-rust/)).
- **Zero External UI Dependencies**: `Makepad` deliberately avoids `wgpu`, `winit`, and `taffy`, implementing its own platform windowing, input, audio, and GPU backends directly on **Metal (MSL)**, **DirectX 11 (HLSL)**, **OpenGL/GLES (GLSL)**, and **WebGL2 (Wasm)**.
- **From `live_design!` (`v1.0`, May 2025) to `Splash` / `script_mod!` (`v2.0` dev, 2026)**:
  - `Makepad 2.0` replaces the `live_design! { ... }` macro with **`Splash` (`script_mod! { ... }`)**, backed by **`makepad-script`**—a custom, minimal-dependency dynamically typed bytecode VM supporting prototype inheritance (`+WidgetBase { ... }`), reactive property propagation, closures, and embedded shader code ([Rust UI Ecosystem Survey](https://github.com/anomalyco/rune/blob/dev/research/02-rust-ui-ecosystem.md)).
  - **No-`rustc` Live Hot Reload (`live_reload.rs`)**: At runtime (`MAKEPAD=lines cargo run` or Makepad Studio), `makepad_platform::live_reload::extract_script_mod_from_file` watches `.rs` files on disk, tokenizes the `script_mod!` block directly without invoking `rustc`, re-evaluates it in the `makepad-script` VM, and patches widget layouts, properties, and GPU shaders in single-digit milliseconds while preserving live Rust struct state.
- **Analytical SDF Shaders & Hybrid GPU Slug Text Engine**:
  - Standard widgets render as instanced quads with Rust-embedded analytical SDF fragment shaders (`DrawQuad`, `DrawColor`, `DrawText`) cross-compiled at runtime to MSL/HLSL/GLSL/WebGL2, paired with a declarative `Animator` state machine (interpolating shader uniforms directly) and `ScrollMotion` flick inertia.
  - **Text Rendering**: Combines **Eric Lengyel's GPU Slug algorithm** (`slug_atlas.rs`, evaluating exact quadratic Bézier winding numbers per pixel in the fragment shader for razor-sharp arbitrary-scale text) with a raster/SDF glyph atlas + `rustybuzz` for small hinted body text.
  - **Layout Trade-off**: Uses a custom `O(N)` single-pass turtle/flow layout (`Walk`, `Layout`, `Flow::Right`/`Down`/`Overlay`, `Size::fill()`/`fit()`)—extremely fast, but less expressive than full CSS Grid/Flexbox (`taffy`) for complex responsive web-style layouts.

### 3.2 Project Robius & `Robrix`: Bridging OS Services, Android JNI, and Cloudflare Push

- **Scope (`project-robius`, MIT)**: Project Robius fills the non-UI OS abstraction gap that pure-Rust GUI toolkits omit—providing cross-platform Rust crates for notifications, haptics, clipboard, file/URL opening, camera/media, and packaging ([Project Robius GitHub](https://github.com/orgs/project-robius/repositories), [Robrix FOSDEM 2025](https://fosdempwa.com/event/5841?year=2025)).
- **Key Robius Building Blocks Relevant to `developing-today/code`**:
  - **`robius-android-env` (MIT)**: Gives Rust crates ergonomic, toolkit-agnostic access to Android Java/JNI state managed by the active UI toolkit.
  - **`robius-packaging-commands` (MIT)**: Companion CLI for `cargo-packager` to bundle desktop and mobile artifacts cleanly.
  - **`robius-push-gateway` (MIT)**: A Matrix push gateway running on **Cloudflare Workers** that bridges APNs (iOS/macOS) and FCM Web Push (Android)—a directly inspectable reference pattern for `id`/Launchpad mobile push delivery on Cloudflare.
  - **`Robrix` (MIT)**: Production multi-platform Matrix client built with Makepad + Robius + `matrix-rust-sdk` + `ruma` targeting Linux, Windows, macOS, iOS/iPadOS, and Android, explicitly evolving toward a decentralized identity/fediverse hub ([`project-robius/robrix`](https://github.com/project-robius/robrix)).

---

## 4. Cross-Platform & Android Comparison Matrix (Late 2026)

| Dimension                         | Linebender `Xilem` / `Masonry` (`0.4.0`)                          | `Makepad` (`v2.0` `Splash`) + Robius                              | `Slint` (`1.18`)                           | `Dioxus` (`0.8`)                            | `Compose Multiplatform` (`1.13`) + UniFFI                                          |
| --------------------------------- | ----------------------------------------------------------------- | ----------------------------------------------------------------- | ------------------------------------------ | ------------------------------------------- | ---------------------------------------------------------------------------------- |
| **License**                       | Apache-2.0                                                        | MIT                                                               | GPLv3 / Commercial / Royalty-free          | MIT / Apache-2.0                            | Apache-2.0                                                                         |
| **Rendering Pipeline**            | `imaging` abstraction (`vello_cpu`, `vello_gpu`, `vello`, `skia`) | Custom Metal/DX11/GLES/WebGL2 SDF shaders + GPU Slug text         | Skia / FemtoVG / `wgpu` + Vello / Software | Native WebView (WRY) or Blitz (Vello/Taffy) | Skia / Skiko (Android native Canvas/Vulkan, WasmGC)                                |
| **Hot Reload**                    | Rust recompile (no built-in DSL VM)                               | **Single-digit ms** `script_mod!` VM hot-reload without `rustc`   | `.slint` live preview                      | Subsecond RSX / Rust hot-patch              | Compose Hot Reload (JVM/Desktop)                                                   |
| **Accessibility**                 | First-class `AccessKit 0.24` (mandatory per widget)               | Early / custom platform integration                               | Mature `AccessKit` + native bridges        | Native DOM / AccessKit (Blitz)              | First-class Android TalkBack / iOS VoiceOver                                       |
| **Android Lifecycle & Build**     | `winit` / `android-activity` (single-Activity limit)              | Custom Makepad Android + `robius-android-env` + `cargo-packager`  | `android-activity` / Gradle bridge         | Native Android WebView / WRY                | **Native Android `Activity`/AGP/Gradle** + Rust core via UniFFI                    |
| **Wasm / Browser Target**         | `xilem_web` (DOM) or `vello_cpu`/`vello_gpu` (WebGL2/SIMD128)     | WebGL2 + Wasm canvas (no DOM semantics)                           | Wasm Canvas2D / WebGL / WebGPU             | Native DOM (Wasm)                           | WasmGC Canvas                                                                      |
| **Best Fit for `id` / Launchpad** | Long-term Rust desktop/canvas UI & shared lower-half crates       | GPU-heavy creative/studio tools & Cloudflare push/Robius patterns | Embedded / kiosk / constrained UI          | Web-first Rust full-stack apps              | **Primary Android app shell** (multi-Activity, Material 3, Play Store) + Rust core |

---

## 5. Failure Modes & Concrete Takeaways for `id`, Launchpad, and Roc

1. **Keep Android Production Apps on Native/Compose + Rust UniFFI Core (Avoid Pure-Rust Single-Activity Trap)**:
   - Community and Robius experience in 2025–2026 confirms that pure-Rust Android UI frameworks relying on `android-activity` + `ndk-context` enforce a **single-Activity, single-context constraint** and complicate `AndroidManifest.xml`, deep links, share intents, background services, and `rust-analyzer` workflows ([Reddit r/rust Android pure-Rust analysis](https://www.reddit.com/r/rust/comments/1pj4axy/best_tech_to_make_an_android_app_entirely_in_rust/)).
   - **Recommendation for `id` Android**: Retain the native Kotlin/Compose + AGP 9 + [UniFFI coroutine bridge](./android-17-webview-gpu-and-uniffi-kotlin-coroutines-2026.md) architecture for Android shipping surfaces, while selectively adopting **Robius's `robius-push-gateway` (Cloudflare Workers → APNs/FCM)** pattern for lightweight decentralized push delivery.
2. **Adopt Linebender's Lower-Half Crates (`vello_cpu` / `vello_gpu`, `parley`, `harfrust`, `skrifa`, `accesskit`) Now—Wait on `Xilem` App Layer**:
   - Linebender's lower-half foundation is now the de facto Rust standard (adopted even by `egui` and `Slint`), and `Masonry 0.4.0`'s `imaging` abstraction + `masonry_testing` headless snapshot harness are strong architectural models for any future custom Rust desktop or ROC Arcade studio shell. However, `Xilem` itself remains pre-1.0 (`0.4.0`) with tuple-type ergonomics and missing declarative animations.
3. **Mine `Makepad 2.0`'s Two Best Ideas for ROC Arcade & `id` Dev Tooling**:
   - **No-Recompile Token-Stream Hot Reload**: `Makepad`'s `live_reload.rs` technique (extracting declarative blocks from source files into a lightweight VM while keeping native state intact) is directly applicable to live-tuning shaders, layouts, and themes in desktop dev tools.
   - **GPU Slug Curve-Winding Text**: For zoomable canvas UIs, infinite boards, or ROC Arcade crisp vector overlays, GPU Slug (`slug_atlas.rs`) eliminates bitmap atlas VRAM blowups across arbitrary zoom levels.

---

## 6. Related Entries in This Catalog

- [Linebender Vello Sparse Strips (`vello_cpu 0.5.0`, `vello_gpu`, `fearless_simd`, 2025–2026)](./linebender-vello-sparse-strips-vello-cpu-050-vello-gpu-hybrid-and-fearless-simd-2025-2026-wasm128-no-std-and-android-2d-rendering-for-id-and-launchpad-2026.md)
- [HarfRust `0.16.2`, Fontations/Skrifa `0.50`, and Parley vs. cosmic-text & HarfBuzz (2026)](./harfrust-0162-fontations-skrifa-050-and-parley-vs-cosmic-text-and-harfbuzz-152-rust-text-stack-for-id-launchpad-android-and-wasm-2026.md)
- [Google Skia Graphite & Rust Migration (2025–2026) vs. Vello & Impeller](./google-skia-graphite-and-rust-migration-2025-2026-dawn-webgpu-backend-fontations-skrifa-android-18-rust-png-codec-graphics-cves-and-vs-vello-impeller-for-id-and-launchpad-2026.md)
- [Slint `1.16`–`1.18` (2026): Rust Declarative UI, wgpu 30, Vello Renderer & Android Insets](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
- [Slint `1.18` (`wgpu` + Vello) vs. Dioxus `0.8` for `id` and Embedded](./slint-118-wgpu-and-vello-vs-dioxus-08-for-id-and-embedded.md)
- [Compose Multiplatform `1.10`–`1.13` & Kotlin `2.2.20`–`2.5.0` (2026)](./compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)
- [Compose Multiplatform `1.13` & Kotlin `2.5` Wasm vs. Dioxus `0.8` & Slint `1.18` for `id` Android](./compose-multiplatform-113-and-kotlin-25-wasm-vs-dioxus-08-and-slint-118-for-id-android-2026.md)
- [Android 17 WebView GPU & UniFFI Kotlin Coroutines (2026)](./android-17-webview-gpu-and-uniffi-kotlin-coroutines-2026.md)

## 7. Primary Sources

- Linebender — [`linebender/xilem` `Cargo.toml` (`masonry 0.4.0`, `masonry_imaging`, `xilem_web`, `masonry_testing`)](https://github.com/linebender/xilem/blob/main/Cargo.toml), [Linebender in December 2025 / Jan 2026](https://linebender.org/blog/tmil-24/), [Vello CPU `0.5.0` on Lib.rs](https://lib.rs/crates/vello_cpu), [Xilem Context7 API reference](https://context7.com/linebender/xilem), and [LinuxLinks Xilem Overview (Aug 2026)](https://www.linuxlinks.com/xilem-cross-platform-rust-ui-framework/).
- Makepad & Rust UI Ecosystem — [Rust UI Ecosystem & Shared Foundation Survey (2025–2026) covering Xilem/Masonry `0.4.0`, Vello Sparse Strips, and Makepad `v2.0` `Splash` / `script_mod!` / `slug_atlas.rs`](https://github.com/anomalyco/rune/blob/dev/research/02-rust-ui-ecosystem.md) and [Awesome Rust Makepad entry](https://www.trackawesomelist.com/rust-unofficial/awesome-rust/).
- Project Robius & Robrix — [Project Robius GitHub Organization (`robrix`, `robius`, `robius-android-env`, `robius-packaging-commands`, `robius-push-gateway`)](https://github.com/orgs/project-robius/repositories), [`project-robius/robrix`](https://github.com/project-robius/robrix), [Robrix FOSDEM 2025 Talk (Kevin Boos)](https://fosdempwa.com/event/5841?year=2025), and [Pure-Rust Android `android-activity` / `ndk-context` constraints discussion](https://www.reddit.com/r/rust/comments/1pj4axy/best_tech_to_make_an_android_app_entirely_in_rust/).
