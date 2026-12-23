# Sokol (`floooh/sokol`, 2025–2026): `sg_view` Resource Views, Experimental Vulkan Backend, `sokol-shdc` & Zig/Rust Arcade Hosts

- **Slug**: `sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`sokol-zig-vs-sdl3-gpu-and-wgpu-for-roc-arcade-host-starter.md`](./sokol-zig-vs-sdl3-gpu-and-wgpu-for-roc-arcade-host-starter.md), [`sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md`](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md), [`wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md`](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Executive Summary

Sokol (`floooh/sokol`) is a suite of standalone, minimal C99 single-header libraries (`sokol_gfx.h`, `sokol_app.h`, `sokol_audio.h`, `sokol_time.h`) designed for tiny executable footprints, WebAssembly as a first-class target, and frictionless FFI across languages—with automatically regenerated bindings for **Zig (`sokol-zig`)**, **Rust (`sokol-rust`)**, Odin, Nim, D, Jai, and C3 ([GitHub — floooh/sokol](https://github.com/floooh/sokol)). Two major late-2025 architectural milestones shaped Sokol's 2026 baseline: the **Resource View Update** (merged August 23, 2025, `#1287`) unifying texture/storage bindings under `sg_view` handles and eliminating pre-baked render-pass attachment objects ([Sokol Resource View Update](https://floooh.github.io/2025/08/17/sokol-gfx-view-update.html)), and the **Experimental Vulkan Backend** (merged December 2, 2025, `#1350`, ~3 kloc) paired with `sokol-shdc` Vulkan SPIR-V output ([Sokol Vulkan Backend](https://floooh.github.io/2025/12/01/sokol-vulkan-backend-1.html)).

## Architecture & Shader Pipeline

1. **Minimal C99 Core + Multi-Backend Parity**:
   - `sokol_gfx.h` wraps GL 3.3 / GLES3 / WebGL2, Metal, D3D11, WebGPU (`SOKOL_WGPU`), and experimental Vulkan behind a uniform handle-based C API.
   - `sokol_app.h` provides unified entry points, single-window/canvas creation, 3D context/swapchain setup, and keyboard/mouse/touch input across Win32, macOS, Linux (X11), iOS, Wasm, Android, and UWP ([GitHub — floooh/sokol](https://github.com/floooh/sokol)).
   - `sokol_audio.h` streams mono/stereo `f32` PCM samples via callback or main-loop push directly to WASAPI, CoreAudio, PulseAudio/ALSA, and Emscripten WebAudio (bypassing SDL Audio/OpenAL wrappers).
2. **`sg_view` Resource Views (Aug 2025)**:
   - Replaced pre-baked `sg_attachments` with transient attachment structs (eliminating combinatorial attachment pre-baking), added storage-buffer binding offsets (aligned to 256 bytes for Android WebGPU compatibility), enabled mipmap/slice texture views (on modern backends; unsupported on WebGL/GLES3/GL4.1), and allowed binding multiple storage images in a single compute pass via `sg_apply_bindings()` ([Sokol Resource View Update](https://floooh.github.io/2025/08/17/sokol-gfx-view-update.html)).
3. **Experimental Vulkan Backend (Dec 2025)**:
   - Implemented in ~3 kloc using modern Vulkan features (`vkBeginRendering`/`vkEndRendering`), double-buffered fixed-size delete queues for deferred destruction, access-state tracking for staging uploads, and one command buffer per pass so pipeline barriers sit cleanly outside dynamic render passes ([Sokol Vulkan Backend](https://floooh.github.io/2025/12/01/sokol-vulkan-backend-1.html)).
   - Frame pacing note: because swapchain/sync waits can stall when `sokol_gfx` calls begin, Sokol recommends placing heavy CPU game simulation _before_ `sokol_gfx` calls inside the frame callback.
4. **`sokol-shdc` Offline Shader Cross-Compiler**:
   - Compiles a single annotated GLSL source (`@vs`, `@fs`, `@program`) through **`glslang` → `SPIRV-Tools` → `SPIRV-Cross` (GLSL/HLSL/MSL) + `Tint` (WGSL)** plus Vulkan SPIR-V, emitting ready-to-import C, Zig (`sokol_zig`), Rust (`sokol_rust`), or YAML-reflected shader modules with automatic clip-space and Y-flip fixups ([sokol-shdc Docs](https://github.com/floooh/sokol-tools/blob/master/docs/sokol-shdc.md)).

## Design Trade-Offs & Failure Modes

| Dimension             | Sokol (`sokol_gfx` + `sokol-shdc`)                                                      | `wgpu` / `SDL3` (`SDL_GPU`)                | Trade-Off                                                                                   |
| :-------------------- | :-------------------------------------------------------------------------------------- | :----------------------------------------- | :------------------------------------------------------------------------------------------ |
| Footprint & Wasm size | Ultra-small C99 headers; Wasm is first-class                                            | Larger Rust (`wgpu`) or C (`SDL3`) runtime | Ideal for sub-1 MB arcade/fantasy-console shells in Wasm                                    |
| Language FFI          | Clean C99 ABI + auto-generated `sokol-zig` & `sokol-rust`                               | Rust-native (`wgpu`) or C ABI (`SDL3`)     | Direct fit for Zig-based `Roc` platforms with zero C++ toolchain                            |
| Safety & validation   | Runtime handle-flavor validation in debug builds (`sg_view` types are runtime flavors)  | Rust borrow/type checks (`wgpu`)           | Mismatched `sg_view` bindslot types fail at runtime, not compile time                       |
| Vulkan maturity       | Experimental (rudimentary GPU memory allocator; double-compiled SPIR-V in `sokol-shdc`) | Production Vulkan (`wgpu` / `SDL_GPU`)     | Production Linux/Android Vulkan games should watch allocator maturation or use GLES3/WebGPU |

### Key Failure Modes

- **Runtime `sg_view` Mismatch**: All resource view flavors share the `sg_view` handle type; binding a texture view to a storage-buffer slot compiles cleanly and is caught only when Sokol's debug validation layer is active ([Sokol Resource View Update](https://floooh.github.io/2025/08/17/sokol-gfx-view-update.html)).
- **Premature Parent Resource Destruction**: Unlike ref-counted D3D/WebGPU/Metal objects, destroying a parent `sg_image` while an `sg_view` is still in use causes dangling GPU references.
- **Shader Bytecode Compilation Host Constraints**: Compiling precompiled HLSL bytecode requires running `sokol-shdc` on Windows, and Metal bytecode requires macOS (source-level GLSL/MSL/HLSL/WGSL/SPIR-V cross-compilation works on Linux CI) ([sokol-shdc Docs](https://github.com/floooh/sokol-tools/blob/master/docs/sokol-shdc.md)).

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - `sg_view` resource-view update merged August 23, 2025 (`#1287`); experimental Vulkan backend merged December 2, 2025 (`#1350`, ~3 kloc) ([Sokol Resource View Update](https://floooh.github.io/2025/08/17/sokol-gfx-view-update.html), [Sokol Vulkan Backend](https://floooh.github.io/2025/12/01/sokol-vulkan-backend-1.html)).
  - `sokol-shdc` uses `glslang`, `SPIRV-Tools`, `SPIRV-Cross`, and `Tint` to emit C, Zig, Rust, and 6+ other language bindings ([sokol-shdc Docs](https://github.com/floooh/sokol-tools/blob/master/docs/sokol-shdc.md)).
- **Gaps to Measure**:
  - Measure exact `sokol-zig` + `Roc` Wasm brotli bundle size vs. `wgpu` and `SDL3` for a 2D sprite-batch arcade shell.

## Cross-Platform, Wasm & Android Implications

- **Wasm**: First-class WebGL2 (`SOKOL_GLES3` + `-s USE_WEBGL2=1`) and WebGPU (`SOKOL_WGPU`) support with minimal binary overhead and direct WebAudio streaming.
- **Android**: Supported by `sokol_app.h` + GLES3/WebGPU/Vulkan (note 256-byte storage buffer offset alignment for Android WebGPU devices) ([Sokol Resource View Update](https://floooh.github.io/2025/08/17/sokol-gfx-view-update.html)).

## Relevance to `developing-today/code` (`Roc` Arcade Catalog `#28437`)

- Because the `Roc` compiler itself is rewritten in Zig, **`sokol-zig`** + **`sokol-shdc`** offers arguably the lightest-weight, zero-C++ host runtime for building a portable `Roc` Arcade platform targeting Linux, macOS, Windows, Android, and WebAssembly from one C99/Zig codebase.
- **Next Action**: See comparative host starter [`sokol-zig-vs-sdl3-gpu-and-wgpu-for-roc-arcade-host-starter.md`](./sokol-zig-vs-sdl3-gpu-and-wgpu-for-roc-arcade-host-starter.md).

## Primary Sources

- [GitHub — floooh/sokol](https://github.com/floooh/sokol)
- [The experimental Sokol Vulkan backend — The Brain Dump (Dec 1, 2025)](https://floooh.github.io/2025/12/01/sokol-vulkan-backend-1.html)
- [The sokol-gfx resource view update — The Brain Dump (Aug 17, 2025)](https://floooh.github.io/2025/08/17/sokol-gfx-view-update.html)
- [sokol-shdc Documentation — floooh/sokol-tools](https://github.com/floooh/sokol-tools/blob/master/docs/sokol-shdc.md)
