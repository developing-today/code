# Linebender Vello Sparse Strips (`vello_cpu` 0.5.0, `vello_gpu` / Hybrid, and `fearless_simd`, 2025–2026): WASM128, `no_std`, and Android 2D Rendering for `id` and `Launchpad`

- **Status:** active (Researched `2026-12-26`; next refresh `2027-06-26`)
- **Lane / Category:** Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Refs:** `#20785`
- **Primary Upstream:** [`linebender/vello`](https://github.com/linebender/vello/releases), [`vello_cpu` `0.5.0` (Dec 7, 2026)](https://lib.rs/crates/vello_cpu), [`anyrender_vello_cpu` `0.19.0` (Nov 16, 2026)](https://docs.rs/crate/anyrender_vello_cpu/latest), [Linebender Blog (`tmil-17` / `tmil-24`)](https://linebender.org/blog/tmil-24/)

## 1. Executive Summary & Architectural Signal

During 2025–2026, the most consequential shift in pure-Rust 2D graphics occurred inside Linebender's `vello` repository: a strategic pivot from **compute-shader-only Vello** (now relocated to `vello_research` / Vello Research) to the **Sparse Strips** architecture ([`vello_cpu`](https://lib.rs/crates/vello_cpu), `vello_common`, `glifo`, and **`vello_gpu`**, formerly `vello_hybrid` until Oct 2, 2026).

While compute-only Vello excels on high-end desktop GPUs for massive vector scenes, real-world mobile and web deployment hit four structural blockers ([Rust UI Ecosystem Audit](https://github.com/anomalyco/rune/blob/dev/research/02-rust-ui-ecosystem.md)): Android Adreno and ARM Mali (e.g., Mali-G52) compute-shader driver bugs and workgroup shared-memory exhaustion, zero WebGL2/downlevel GLES support, transient GPU bump-buffer overflow on complex paths, and heavy shader compilation startup latency. Sparse Strips solves these by moving path flattening and 4-pixel-tall horizontal anti-aliased strip generation onto a shared CPU crate (`vello_common`) backed by portable SIMD (`fearless_simd`), then offering both a **pure-CPU rasterizer (`vello_cpu` `0.5.0`)** and a **vertex/fragment GPU rasterizer (`vello_gpu` over `wgpu` or WebGL2)** that requires no compute shaders.

For **`developing-today/code`** (`id` Android/desktop/web, `Launchpad`, and `ROC Arcade` headless golden-frame rendering), Sparse Strips provides a single MIT/Apache-2.0 pure-Rust 2D engine that compiles cleanly to `aarch64` Android, `x86_64`, `wasm32` SIMD128, and even `no_std + libm` targets without dragging in Skia's C++ toolchain or compute-shader driver risk.

## 2. 2025–2026 Evolution & Verified Release Timeline

| Date                 | Crate / Milestone                                                                                                                                    | Verified Change                                                                                                                                                                                                   | Significance                                                                                             |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| May 9, 2025          | [`vello_cpu` `0.0.1`](https://lib.rs/crates/vello_cpu), [Linebender May 2025](https://linebender.org/blog/tmil-17/)                                  | Initial `vello_cpu` release; `vello#1008` (`no_std`), `vello#1011` (native WebGL backend for `vello_hybrid`), `vello#937` (bitmap & COLR glyphs)                                                                  | Established `no_std` CPU rendering and WebGL2-compatible hybrid path                                     |
| Aug 22, 2025         | [Servo Blog](https://servo.org/blog/2025/08/22/this-month-in-servo/)                                                                                 | Servo added experimental `vello_cpu` Canvas 2D backend (`--pref dom_canvas_vello_cpu_enabled`)                                                                                                                    | Independent browser-engine validation of `vello_cpu` correctness                                         |
| Dec 2025 – Jan 2026  | [Linebender Dec 2025 (`tmil-24`)](https://linebender.org/blog/tmil-24/)                                                                              | `vello#1294` (`u8` vs `f32` pipelines), `vello#1327` (opaque image overdraw elimination, ~30% speedup on flower benchmark), `vello#1325` (lower wide-tile memory), `fearless_simd` native vector backing (`#159`) | Separated speed-optimized `u8` runtime path from high-precision `f32` snapshot path                      |
| Jul 29 – Oct 2, 2026 | `vello_cpu` `0.1.0` → `0.3.0`; `vello_hybrid` renamed `vello_gpu` (`2026-10-02`)                                                                     | Stabilized `vello_common` / `vello_cpu` / `vello_gpu` + `glifo` glyph atlas crate over `skrifa`                                                                                                                   | Consolidated shared Rust UI stack (`taffy` + `parley`/`fontique`/`harfrust`/`skrifa` + `kurbo`/`peniko`) |
| Nov 11 – Dec 7, 2026 | [`vello_cpu` `0.4.0` → `0.5.0`](https://lib.rs/crates/vello_cpu), [`anyrender_vello_cpu` `0.19.0`](https://docs.rs/crate/anyrender_vello_cpu/latest) | Rust 2024 edition (`MSRV 1.89`); 14 releases (5 breaking); active adoption by Dioxus/Blitz (`anyrender`), Slint (`renderer-vello`), and `egui` `0.37+` (`epaint`)                                                 | Rapid convergence as the default pure-Rust 2D rasterizer below Rust UI frameworks                        |

## 3. Core Architecture & Design Trade-Offs

### 3.1 The Sparse Strips Pipeline (`vello_common` → `vello_cpu` / `vello_gpu`)

Originating from Laurenz Stampfl's 2025 ETH Zürich master's thesis (_High-performance 2D graphics rendering on the CPU using sparse strips_), the pipeline splits 2D rendering into two cleanly decoupled phases ([Infinite Canvas Lesson 35](https://infinitecanvas.cc/guide/lesson-035)):

1. **CPU Path Flattening & 4×N Strip Tiling (`vello_common`):** `kurbo::BezPath` curves are flattened and packed into compact 4-pixel-tall horizontal `Strip` spans (`x`, `width` as a multiple of 4, `alpha_idx`, and `fill_gap` flag indicating solid interior spans between edges).
2. **Backend Fine Rasterization & Compositing:**
   - **`vello_cpu` (`0.5.0`):** Rasterizes and composites strips entirely on the CPU via **`fearless_simd`** (explicit NEON on `aarch64`, SSE4.2/AVX2 on `x86_64`, and **WASM SIMD128**). Exposes two compile-time and runtime selectable pipelines: **`u8_pipeline`** (`RenderMode::OptimizeSpeed`, preferred for interactive apps) and **`f32_pipeline`** (`RenderMode::OptimizeQuality`, slower but higher numerical precision for golden test snapshots). Disabling one pipeline trims binary size.
   - **`vello_gpu` (formerly `vello_hybrid`):** Uploads the tiny strip buffer to the GPU and executes rasterization, image sampling, gradients, clip masks, and blurred rounded rects in standard vertex + fragment shaders over `wgpu` or **WebGL2**—avoiding compute shaders entirely.

### 3.2 Feature Flags, `no_std`, and Binary Footprint

From [`vello_cpu` `0.5.0`](https://lib.rs/crates/vello_cpu):

- `std` (default) vs. `libm` (`no_std` math fallback; `std` overrides `libm`).
- `png` (default, implies `std`), `text` (default, `glyph_run`), `multithreading` (optional, implies `std`).
- `u8_pipeline` (default) and `f32_pipeline` (at least one required).
- **Pure 2D scope:** Like compute Vello, Sparse Strips is strictly a 2D renderer—viewport culling, dirty-rect invalidation, and spatial indexing remain the host framework's responsibility (e.g., Xilem, Blitz, Slint).

### 3.3 Failure Modes & Known Limitations (Verified in `0.5.0`)

- **Filter-graph panics:** Complex filter graphs are **not supported and will panic** in `vello_cpu` `0.5.0`; in `multithreading` mode, **even simple filters are currently unsupported** ([`vello_cpu` README](https://lib.rs/crates/vello_cpu)).
- **Evolving API & breaking cadence:** 5 breaking releases across 14 versions (`0.0.1`–`0.5.0`); `Resources` lifecycle and experimental glyph caching APIs are still unstable, and MSRV bumps (currently Rust `1.89`, Rust 2024 edition) may happen even in patch releases.
- **Performance headroom:** Upstream notes remaining optimization headroom specifically on `x86_64` and multi-threaded scaling, whereas `aarch64` NEON and WASM SIMD128 already show strong performance.

## 4. Ecosystem Convergence & Cross-Platform / Android / Wasm Implications

- **Shared Rust UI Foundation:** Across Dioxus/Blitz (`anyrender_vello_cpu` `0.19.0`), Slint (`renderer-vello` / `i-slint-renderer-anyrender`), `egui` `0.37+`, and Xilem, Rust UI frameworks are converging on the same lower layers: `taffy` (layout), `parley` + `fontique` + `harfrust` + `skrifa` (text/ICU4X shaping), `kurbo` + `peniko` (2D geometry/styles), `accesskit` (accessibility), and Sparse Strips (`vello_cpu` / `vello_gpu`) for rendering.
- **Android (`aarch64` & 16 KB page alignment):** Because `vello_cpu` + `vello_gpu` eliminate compute shaders and C++ Skia native `.so` dependencies, they sidestep Adreno/Mali compute-driver bugs and simplify pure-Rust `cargo-ndk` / Nix builds for `id` Android.
- **WebAssembly (`wasm32` SIMD128 & WebGL2):** `vello_cpu` runs natively in browser Wasm with SIMD128 (zero GPU context required), while `vello_gpu` targets WebGL2 without requiring WebGPU compute support—unlocking broad browser compatibility for `Launchpad` and `id` web surfaces.

## 5. Concrete Relevance to `id`, `Launchpad`, and `ROC Arcade`

1. **Deterministic Golden-Frame & Headless CI Rendering (`f32_pipeline`):** `vello_cpu` with `f32_pipeline` (`OptimizeQuality`) and `no_std`/`std` headless execution gives `id` UI components and `ROC Arcade` vector HUDs deterministic CPU golden-frame snapshot testing in Nix CI without needing a GPU or Xvfb/Mesa driver stack.
2. **Safe Mobile/Web Fallback for `id` & `Launchpad`:** Pairing `vello_gpu` (WebGL2/`wgpu` fragment shaders) with `vello_cpu` (`u8_pipeline`, NEON/WASM128) avoids compute-shader crashes on mid-tier Android Mali/Adreno GPUs while keeping a single Rust scene representation (`kurbo`/`peniko`).
3. **Guard Against `0.5.0` Filter Panics:** Any prototype in `developing-today/code` using `vello_cpu` must avoid complex SVG/CSS filter graphs (and disable `multithreading` when simple filters are present) until upstream removes the panic paths.

## 6. Related Research Catalog Notes

- [Dioxus 0.7–0.8 Alpha: Subsecond Hot-Patching, Blitz WGPU Native, Wasm Split, and Android 16 KB](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
- [Slint 1.16–1.18: Rust Declarative UI, WGPU 30, Vello Renderer, and Android Insets](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
- [GPUI 0.30 Standalone & GPUI Kit 1.0: Blade Graphics & AccessKit vs. Dioxus, Slint, and Tauri](./gpui-030-standalone-and-gpui-kit-100-dec-2026-rust-gpu-ui-blade-graphics-accesskit-vs-dioxus-slint-and-tauri-for-id-and-launchpad-2026.md)
- [Google Highway 1.4.0: Length-Agnostic SIMD Runtime Dispatch and WASM128](./google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026.md)
- [Android 17 WebView GPU and UniFFI Kotlin Coroutines](./android-17-webview-gpu-and-uniffi-kotlin-coroutines-2026.md)
- [Binaryen `wasm-opt` 125–134a: Wasm 3.0 Stack Switching, FP16 SIMD, and `wasm-split`](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)
