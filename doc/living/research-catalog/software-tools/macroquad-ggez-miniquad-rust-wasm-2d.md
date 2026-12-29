# Macroquad & Miniquad: Zero-Boilerplate Rust 2D Engines for Wasm32 & Android

- **Slug**: `macroquad-ggez-miniquad-rust-wasm-2d`
- **Category**: Lightweight Cross-Platform 2D Game Engines & Graphics Hosts
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Catalog Entries**:
  - [Godot 4 Web/Wasm32 & Android Export Pipelines](./godot4-web-wasm-android-export-pipeline.md)
  - [PICO-8 Fantasy Console Architecture](./pico8-fantasy-console-architecture-clones.md)
  - [Roc Language](./roc.md)
  - [ROC Arcade Program Census](../../../roc-arcade-program/CENSUS.md)
  - [ROC Arcade Program Requirements](../../../roc-arcade-program/REQUIREMENTS.md)

## 1. Executive Summary

**Macroquad** (`0.4`, Apache-2.0 / MIT) and its underlying windowing/rendering crate **Miniquad** (Apache-2.0 / MIT) form a deliberately minimal, raylib-inspired Rust 2D game stack targeting Windows, Linux, macOS, HTML5/Wasm32, Android, and iOS from a single codebase with no platform `#ifdef` boilerplate ([not-fl3/macroquad](https://github.com/not-fl3/macroquad), [not-fl3/miniquad](https://github.com/not-fl3/miniquad)). Two architectural choices make the pair uniquely relevant as a lean baseline against heavier engines like [Godot 4](./godot4-web-wasm-android-export-pipeline.md): (1) Macroquad uses Rust's `async`/`await` (`#[macroquad::main]` + `next_frame().await`) with **zero external async runtime** (no Tokio, no executors, no `futures-rs`) solely to suspend and resume `main()`'s stack across browser Wasm and Android event loops, and (2) Miniquad targets ubiquitous low-end APIs (OpenGL 2.2/3, GLES 2/3, Metal, and **WebGL 1** on Wasm) with single-file, copy-pasteable platform backends that compile from `cargo clean` in seconds.

## 2. Architecture & Backend Matrix

| Layer                    | Crate & License                       | Supported Backends                                                                                                                     | Key Capabilities & Explicit Non-Goals                                                                                                                                  |
| ------------------------ | ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **2D Engine & UI**       | `macroquad` (`0.4`, Apache-2.0 / MIT) | Inherits all `miniquad` targets via single codebase                                                                                    | Automatic 2D geometry batching, built-in immediate-mode UI, zero-dep `async`/`await` main loop, optional `particles` / `physics-platformer` / `tiled` companion crates |
| **Rendering & Platform** | `miniquad` (Apache-2.0 / MIT)         | Windows (GL 2.2/3), Linux (GL 2.2/3, GLES 2/3), macOS (GL 3, Metal), iOS (GLES 2/3, Metal), **WASM (WebGL 1)**, **Android (GLES 2/3)** | Fast clean builds, low-end device support, hackable single-file backends. **Non-goals**: Vulkan/DX12 and type-level GPU state validation                               |
| **Browser Loader**       | `mq_js_bundle.js` / `gl.js`           | `<canvas id="glcanvas">` + `load("app.wasm")`                                                                                          | Static JS glue + `wasm32-unknown-unknown` binary; no `wasm-bindgen` or npm bundler required                                                                            |
| **Android Packaging**    | `notfl3/cargo-apk` (`cargo quad-apk`) | Dockerized APK build (`target/android-artifacts/(debug\|release)/apk`)                                                                 | `log-impl` forwards Rust logs to `adb`; zero Android-specific game code required                                                                                       |

## 3. History & Design Philosophy

- **Zero-runtime `async`/`await` vs. Emscripten Asyncify**: Traditional desktop loops (`loop { handle_input(); update(); draw(); }`) block the browser main thread on Wasm. C++ ports solve this with binary instrumentation like Emscripten Asyncify, which inflates Wasm size and call overhead. Macroquad instead leverages Rust's built-in `Future` state-machine transform so `next_frame().await` yields control back to `requestAnimationFrame` on Wasm and the native event loop on Android without pulling in Tokio or `futures-rs` ([not-fl3/macroquad](https://github.com/not-fl3/macroquad)).
- **Forkability over abstraction**: Miniquad's README explicitly prioritizes **hackability and forkability**—keeping each platform backend in roughly one standalone pure-Rust file free of deep internal abstractions so game developers can patch hardware quirks directly rather than fighting layers of wrappers ([not-fl3/miniquad](https://github.com/not-fl3/miniquad)).
- **Active maintenance (2025–2026)**: Both repositories remain active (`not-fl3/macroquad`: 4.8k stars, 752 commits, recent font-atlas growth fix `8d602d3`; `not-fl3/miniquad`: 2.1k stars, 764 commits, Metal render-pass encoder coalescing `39c928f`).

## 4. Build Workflow, Performance & Trade-Offs

### 4.1 Compilation & Dev-Mode Optimization

- **Author-reported clean compile times**: Miniquad reports `~5s` from `cargo clean` for both desktop and web; Macroquad reports `16s` after `cargo clean` on an older ThinkPad x230 laptop ([not-fl3/miniquad](https://github.com/not-fl3/miniquad), [not-fl3/macroquad](https://github.com/not-fl3/macroquad)).
- **Mandatory dev-profile tip**: Macroquad's README recommends adding `[profile.dev.package.'*'] opt-level = 3` in `Cargo.toml`, which speeds up debug-mode image loading and frame performance several-fold while keeping incremental game-crate rebuilds fast ([not-fl3/macroquad](https://github.com/not-fl3/macroquad)).
- **Linux system deps & NixOS**: Ubuntu requires `pkg-config`, `libx11-dev`, `libxi-dev`, `libgl1-mesa-dev`, and `libasound2-dev`; Miniquad ships a `shell.nix` for NixOS development environments.

### 4.2 Trade-Offs & Failure Modes

- **WebGL 1 ceiling on Wasm**: Targeting WebGL 1 maximizes compatibility (including iOS Safari, Firefox, and Chrome), but excludes compute shaders, WebGPU pipelines, and modern WebGL 2 instancing/UBO features without dropping down to custom JS/WebGPU bindings.
- **No type-checked GPU state**: Miniquad guarantees Rust memory safety (no UB), but deliberately leaves GPU pipeline/state correctness to the caller—misconfigured uniforms or render passes surface as runtime GL/Metal errors rather than compile-time type errors ([not-fl3/miniquad](https://github.com/not-fl3/miniquad)).
- **Android 16 KB ELF page-size & modern NDK compliance**: Miniquad's documented Android path relies on the `notfl3/cargo-apk` Docker image (`cargo quad-apk build`). For Android 15+/17 Play Store compliance (mandatory 16 KB ELF segment alignment via NDK r28+ and `-Wl,-z,max-page-size=16384`), teams cannot blindly trust older Docker images and must verify NDK/linker versions or integrate the compiled `.so` into a standard Gradle/NDK r28+ wrapper.
- **Audio & input depth**: Macroquad/Miniquad cover basic 2D sprites, immediate UI, and simple audio/touch, but lack built-in beat-clock mixers (compare Kira) or complex gamepad/accessibility pipelines without companion crates.

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm32 arcade cartridges**: Compiling directly to `wasm32-unknown-unknown` with `mq_js_bundle.js` avoids heavy engine runtimes (such as Godot 4's multi-megabyte Wasm template) and works from static file hosting with zero build-tool bundlers.
- **Android (Launchpad)**: Embedding `miniquad` as a host layer requires verifying 16 KB ELF alignment (`readelf -l` `LOAD` alignment `0x4000`), verifying touch/gamepad input precision, and aligning lifecycle pause/resume with Android 17 background audio hardening.

## 6. Evidence Classification

### Verified Facts

- `not-fl3/macroquad` (`0.4`, Apache-2.0 / MIT) provides single-codebase 2D rendering with automatic geometry batching, built-in immediate-mode UI, and a zero-dependency `async`/`await` main loop (no Tokio, no executors, no `futures-rs`) targeting Windows, Linux, macOS, HTML5/Wasm32, Android, and iOS; recommends `[profile.dev.package.'*'] opt-level = 3` ([not-fl3/macroquad](https://github.com/not-fl3/macroquad)).
- `not-fl3/miniquad` (Apache-2.0 / MIT) supports Windows (GL 2.2/3), Linux (GL 2.2/3, GLES 2/3, `shell.nix`), macOS (GL 3, Metal), iOS (GLES 2/3, Metal), WASM (WebGL 1), and Android (GLES 2/3 via `notfl3/cargo-apk` / `cargo quad-apk`), and explicitly lists Vulkan/DX12 and type-level GPU state guarantees as non-goals ([not-fl3/miniquad](https://github.com/not-fl3/miniquad)).

### Vendor / Project Claims

- Clean-build timings (`~5s` for `miniquad` desktop/web; `16s` for `macroquad` on a ~6-year-old ThinkPad x230) and "no code modifications for Android required, everything should just works" are author-reported benchmarks/claims in the upstream READMEs ([not-fl3/macroquad](https://github.com/not-fl3/macroquad), [not-fl3/miniquad](https://github.com/not-fl3/miniquad)).

### Speculation & Open Benchmark Questions

- Exact stripped `wasm-opt -Oz` + Brotli payload size for a representative 2D ROC Arcade cartridge hosted on `miniquad` vs. Godot 4's ~5 MB baseline has not yet been measured in this repo.
- Whether `notfl3/cargo-apk`'s default Docker image ships NDK r28+ 16 KB ELF alignment out of the box requires direct inspection of the container's NDK version and `readelf -l` verification on produced `.so` files.

## 7. Primary Citations

1. [GitHub: `not-fl3/macroquad`](https://github.com/not-fl3/macroquad) — Features, supported platforms, `0.4` setup, zero-dependency `async`/`await` rationale, `mq_js_bundle.js` Wasm loader, and `[profile.dev.package.'*'] opt-level = 3` tip.
2. [GitHub: `not-fl3/miniquad`](https://github.com/not-fl3/miniquad) — Platform/API matrix (GL/GLES/Metal/WebGL 1), `shell.nix`, `cargo quad-apk` Android workflow, and explicit goals vs. non-goals.

## Supplemental: Relevance to `developing-today/code`

- **ROC Arcade (`doc/roc-arcade-program/`, `#28437`)**: `miniquad` is a strong candidate for a tiny, zero-bundler Rust graphics/input host for 2D retro cartridges where WebGL 1 ubiquity and sub-megabyte Wasm payloads matter more than 3D/WebGPU shaders.
- **Roc (`pkgs/id/apps/*/core/App.roc`)**: Keep `App.roc` strictly pure (`init`, `step`, `render_cmds`); let a thin `miniquad` or `macroquad` host translate `RenderCmd` batches into batched 2D quads and map `next_frame().await` to fixed-timestep ticks.
- **Super & `id`**: Super's web player can serve `miniquad`-hosted Wasm cartridges from content-addressed `id` blobs with only a static `<canvas>` + JS loader, avoiding heavyweight engine runtimes for simple 2D arcade titles.
- **Launchpad (Android) & Fleet**: Do not adopt `notfl3/cargo-apk` blindly for Launchpad—build `miniquad` native `.so` libraries through Launchpad's pinned Nix/NDK r28+ Gradle pipeline with 16 KB ELF page-alignment checks in Fleet CI.
