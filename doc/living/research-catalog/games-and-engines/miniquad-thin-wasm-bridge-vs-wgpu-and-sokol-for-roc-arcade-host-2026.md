# Miniquad Thin Wasm Bridge vs. `wgpu` & Sokol for ROC Arcade Host

- **Slug**: `miniquad-thin-wasm-bridge-vs-wgpu-and-sokol-for-roc-arcade-host-2026`
- **Category**: `games-and-engines`
- **Lane**: Lane 1 — Games & Engines
- **Status**: `r2` (promoted from `r1` starter synthesis on `2026-12-27`)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Macroquad `0.4.16` & Miniquad `0.4.11` Deep Dive](./macroquad-0416-and-miniquad-0411-2025-2026-minimalist-rust-wasm-android-host-and-soundness-tradeoffs-2026.md)
  - [Sokol `sokol_gfx` Vulkan Resource Views & Zig/Rust Arcade Hosts](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md)
  - [`wgpu` & Naga Pure-Rust WebGPU/Vulkan/Metal/DX12 Layer](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)

## Executive Summary

Selecting the graphics and platform host layer for the **ROC Arcade** runtime involves a sharp trade-off between **Wasm bundle size / compile speed** (`miniquad`), **modern GPU portability & safety** (`wgpu`), and **minimal C-ABI footprint with modern backends** (`sokol_gfx` + `sokol-shdc`).

Primary-source findings from 2025–2026 sharpen the architecture decision:

1. **Measured `wgpu` Dual-Backend Wasm Bloat (`+1.93 MB` raw / `+494 KB` brotli)**: A December 11, 2026 production measurement (`anomalyco/rune#6380`) proved that compiling `wgpu/webgl` alongside WebGPU into a single Wasm binary unconditionally pulls in `wgpu-core`, the GLES HAL, and `naga`, inflating the binary by **`+1.93 MB` raw (`13.9 -> 15.8 MB`), `+0.69 MB` gzip, and `+494 KB` brotli-11 (`3.55 -> 4.05 MB`, ~14% bloat)** even under `opt-level = "z"` and fat LTO. The proven mitigation is building **two separate Wasm variants (`webgpu` and `webgl`)** and selecting at load time via `navigator.gpu` feature detection.
2. **Unpatched `macroquad` Soundness Advisory (`GHSA-gg76-hg3v-5q6c` / `RUSTSEC-2025-0035`)**: `macroquad` (`<= 0.4.14`, no patched release) carries a **High-severity (CVSS 4.0 `8.7`) CWE-416 Use-After-Free** advisory driven by pervasive unprincipled mutable statics (`not-fl3/macroquad#333`, `#634`, `#723`, `#746`). While `miniquad` itself is smaller and lower-level than `macroquad`, its architectural pattern relies on global mutable state, lacks headless CI/server separation, and omits Vulkan, WebGPU, and compute shaders.
3. **Recommended ROC Arcade Split**: Standardize the production ROC Arcade host shell on **`wgpu` with split `webgpu`/`webgl` Wasm builds** (or **`sokol_gfx` via C-ABI** where ultra-thin native/Wasm binary size and Vulkan/Metal/D3D11/WebGPU parity are paramount), while borrowing `miniquad`'s **zero-`wasm-bindgen` hand-written JS import bridge** strictly for tiny browser cartridge previews and fast Nix dev loops.

## Architecture, Bridge Mechanics & State Model

### Three Host Models Compared

| Dimension                     | `miniquad` (Thin JS Bridge)                                                   | `wgpu` (Pure-Rust WebGPU + Naga)                               | `sokol_gfx` + `sokol-shdc` (C-ABI)                                                |
| :---------------------------- | :---------------------------------------------------------------------------- | :------------------------------------------------------------- | :-------------------------------------------------------------------------------- |
| **Wasm JS Interop**           | Hand-written `gl.js` (`WebAssembly.instantiate` imports; zero `wasm-bindgen`) | `wasm-bindgen` + `web-sys` (async Promise-based WebGPU init)   | Emscripten / minimal C-ABI JS glue                                                |
| **GPU Backends**              | OpenGL / GLES / WebGL1-2 / Metal (no Vulkan, no WebGPU, no compute)           | WebGPU, Vulkan, Metal, DX12, OpenGL ES / WebGL2                | Vulkan, Metal, D3D11, GL/GLES3, WebGL2, WebGPU                                    |
| **Shader Pipeline**           | Raw GLSL strings (backend-specific)                                           | WGSL compiled/translated via `naga`                            | Cross-compiled ahead-of-time via `sokol-shdc` (GLSL -> SPIR-V/MSL/HLSL/WGSL)      |
| **Incremental Compile Time**  | Very fast (~5 s typical in Rust dev loop)                                     | Slower (large dependency graph + `naga`)                       | Fast C compilation; small Rust FFI wrapper                                        |
| **Headless / Server CI Mode** | Poor (coupled to window/event loop)                                           | Strong (headless Vulkan/Metal/DX12/software adapters)          | Moderate (`sokol_gfx` decoupled from `sokol_app`)                                 |
| **Memory & Safety Profile**   | Raw FFI + global JS state; `macroquad` layer has `RUSTSEC-2025-0035` UAF      | Safe Rust API with runtime validation; large translation layer | Unsafe C-ABI boundary; explicit pooled resource handles (`sg_buffer`, `sg_image`) |

### Mechanics of `miniquad`'s Raw JS Bridge vs. `wgpu` Wasm

- **`miniquad` (`gl.js`)**: Exports a flat table of WebGL/input/audio functions directly into `WebAssembly.instantiate`'s import object, passing linear-memory pointers and lengths without generating `wasm-bindgen` glue. This eliminates `wasm-bindgen` CLI version pinning and keeps simple 2D builds tiny, at the cost of global mutable JS state (`gl.js` auto-executes globals) and friction when interoperating with the broader `wasm-bindgen` / `web-sys` ecosystem.
- **`wgpu` on Wasm**: When targeting native WebGPU (`wgpu` without the `webgl` feature), `wgpu` delegates directly to browser WebGPU APIs via `web-sys`, avoiding `wgpu-core` and `naga` translation overhead in the Wasm binary. Adding the `webgl` feature into the _same_ Wasm build drags `wgpu-core`, the GLES HAL, and `naga` into the payload unconditionally.

## History, Evolution & Soundness Trajectory (2025–2026)

1. **`RUSTSEC-2025-0035` / `GHSA-gg76-hg3v-5q6c`**: Filed against `macroquad` (built atop `miniquad`) after multiple reproducible safe-Rust use-after-free bugs (`#333`, `#634`, `#723`, `#746`) stemming from global mutable context pointers. As of late 2026, no patched `macroquad` version resolves the advisory, reinforcing that a multi-game host runtime should avoid global-static graphics contexts.
2. **Split-Bundle `wgpu` Pattern (December 2026)**: Real-world Rust/Wasm projects (e.g., `anomalyco/rune#6380`) documented the exact `+494 KB` brotli / `+1.93 MB` raw cost of shipping unified `webgpu+webgl` Wasm bundles, establishing dual-artifact builds (`app_webgpu.wasm` + `app_webgl.wasm` selected by `Boolean(navigator.gpu)`) as the clean production standard.
3. **Sokol's Vulkan & WebGPU Maturation**: `sokol_gfx` added explicit Vulkan resource views and `sokol-shdc` WGSL output, giving C-ABI hosts (such as Roc/Zig/Rust arcade shells) modern backend parity without pulling a runtime shader compiler (`naga`) into the `.wasm` payload.

## Trade-Offs, Failure Modes & Benchmarks

### Measured & Reported Wasm Footprint

- **Verified Measurement (`anomalyco/rune#6380`, Dec 11, 2026)**: Under `opt-level = "z"` and fat LTO, enabling `wgpu/webgl` alongside WebGPU increased `.wasm` size from **`13.9 MB` to `15.8 MB` raw (`+1.93 MB`)**, **`+0.69 MB` gzip**, and **`3.55 MB` to `4.05 MB` brotli-11 (`+494 KB`, ~14%)**. Splitting the build recovers the entire `wgpu-core` + GLES HAL + `naga` footprint for WebGPU-capable browsers.
- **Baseline Translation Overhead**: Engineering analyses of Rust + `wgpu` on Wasm report that `wgpu`'s abstraction layer adds several hundred KB uncompressed even before application assets, whereas a `miniquad`-style raw JS bridge adds only tens of KB of JS/Wasm glue.

### Wasm + WebGPU Operational Failure Modes

1. **`memory.grow()` `TypedArray` Detachment**: In Wasm + WebGPU/WebGL bridges, any Wasm linear memory growth (`memory.grow()`) immediately detaches all existing JS `TypedArray` views (`Uint8Array`, `Float32Array`) into `wasm.memory.buffer`. Staging vertex/uniform uploads must re-acquire views after allocations or upload from a fixed pre-allocated ring buffer.
2. **Async WebGPU Pipeline Initialization**: Unlike synchronous OpenGL/WebGL calls in `miniquad`, WebGPU `requestAdapter`, `requestDevice`, and `createRenderPipelineAsync` are Promise-based. Arcade hosts must pre-compile pipelines during cartridge load rather than lazily on the first draw call to prevent frame-one stutter.
3. **Headless Deterministic Testing Gap**: `miniquad`'s tight coupling to browser/window event loops makes headless deterministic simulation and golden-frame CI testing harder than `wgpu`'s headless adapter or `sokol_gfx`'s decoupled render context.

## Cross-Platform, Wasm & Android Implications

- **Web / Wasm**: Emit two Wasm artifacts for `wgpu` hosts (`roc_arcade_webgpu.wasm` and `roc_arcade_webgl.wasm`) behind a tiny JS loader that checks `navigator.gpu` and falls back cleanly on older devices or WebView shells without WebGPU.
- **Android (`Launchpad`)**: `wgpu` (Vulkan backend) and `sokol_gfx` (Vulkan/GLES3) both support modern Android GPUs cleanly; `miniquad` is limited to GLES on Android and cannot access Vulkan or compute shaders for future ROC Arcade post-processing or audio-visualizers.
- **Nix Reproducibility**: `miniquad`'s zero-`wasm-bindgen` bridge simplifies Nix builds by avoiding `wasm-bindgen-cli` version lockstep, whereas `wgpu` requires pinning `wasm-bindgen-cli` to the exact `Cargo.lock` crate version in the Nix flake.

## Epistemic Boundaries

- **Verified Facts**:
  - `GHSA-gg76-hg3v-5q6c` / `RUSTSEC-2025-0035` rates `macroquad <= 0.4.14` as High severity (CVSS 4.0 `8.7`, CWE-416 Use-After-Free) with no patched version, citing `not-fl3/macroquad#333`, `#634`, `#723`, and `#746`.
  - `anomalyco/rune#6380` (Dec 11, 2026) measured `wgpu/webgl` dual-backend overhead at `+1.93 MB` raw (`13.9 -> 15.8 MB`), `+0.69 MB` gzip, and `+494 KB` brotli-11 (`3.55 -> 4.05 MB`, ~14%) under `opt-level = "z"` and fat LTO.
  - `memory.grow()` invalidates JS `TypedArray` views into Wasm linear memory, and WebGPU device/pipeline setup is Promise-based.
- **Vendor & Author Claims**:
  - `miniquad`'s ~5 s clean compile speed and "several hundred KB" baseline `wgpu` translation overhead are reported in developer articles and ecosystem write-ups and will vary with host crate graph and compiler flags.
- **Speculation & Open Questions**:
  - Exact brotli `.wasm` delta for a minimal **ROC Arcade cartridge shell** (with zero non-arcade engine crates) comparing `miniquad`, `sokol_gfx`, and split `wgpu` still needs a direct in-repo benchmark once the Roc C-ABI host interface freezes.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Roc` (298-Game ROC Arcade Host)**: Do **not** build the production ROC Arcade host on `macroquad` (blocked by unpatched `RUSTSEC-2025-0035` and lack of headless CI/WebGPU/Vulkan). Use **`wgpu` with split `webgpu`/`webgl` Wasm bundles** (or **`sokol_gfx` via Roc's C-ABI** with `sokol-shdc` ahead-of-time shader cross-compilation) so every cartridge gets headless deterministic testing, Vulkan/Metal/DX12/WebGPU parity, and lean browser delivery.
- **`id` (Browser Cartridge Previews & Instant Play)**: Use a `navigator.gpu` bootstrap shim to load the lean `webgpu`-only Wasm shell by default, falling back to `webgl` only when needed; reserve a `miniquad`-inspired raw JS import bridge only for ultra-minimal static cartridge thumbnails or Nix fast-iteration sandboxes.
- **`Launchpad` (Android Host Runtime)**: Standardizing the host on `wgpu` (Vulkan) or `sokol_gfx` (Vulkan/GLES3) gives `Launchpad` first-class Android GPU support without carrying legacy GLES-only limits.
- **`Super` & `Fleet` (Nix CI & Build Caching)**: Pin `wasm-bindgen-cli` to `Cargo.lock` in Nix flakes for `wgpu` builds and cache both `webgpu` and `webgl` Wasm outputs in the Cloudflare Nix binary cache so CI builds stay fast and reproducible.

## Primary Citations

- [GitHub Advisory `GHSA-gg76-hg3v-5q6c` — `macroquad` Use-After-Free (CVSS 4.0 `8.7`)](https://github.com/advisories/GHSA-gg76-hg3v-5q6c)
- [RustSec Advisory `RUSTSEC-2025-0035` — `macroquad` Unsound Mutable Statics](https://rustsec.org/advisories/RUSTSEC-2025-0035.html)
- [GitHub `anomalyco/rune#6380` — Split `wgpu` WebGPU & WebGL2 Wasm Builds (`+1.93 MB` raw / `+494 KB` brotli Measurement, Dec 11, 2026)](https://github.com/anomalyco/rune/issues/6380)
- [MySimulator — WebAssembly + WebGPU Trade-offs (`memory.grow()`, Async Pipelines, Overhead)](https://www.mysimulator.uk/content/articles/wasm-webgpu-tradeoffs.html)
- [Rustify — Rust GPU Computing with `wgpu` (2026)](https://rustify.rs/articles/rust-gpu-computing-wgpu-2026)
