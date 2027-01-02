# Wicked Engine `0.72.156` (Dec 2026), Sokol Dec 2026 Dynamic State & `sokol-shdc` Nov 2026 Refresh for ROC Arcade

**Date:** 2027-01-01
**Lane:** Research Library Lane 1 — Games & Engines (`games-and-engines`)
**Refs:** #20785, #28437
**Batch:** `research-library-lane1-b233-v1`
**Status:** Producer-complete, statically audited (`compiled_by_producer: false`)

## Scope & Context

This entry adds primary coverage for **Wicked Engine (`turanszkij/WickedEngine`, through `0.72.156` on Dec 2, 2026)** and refreshes our existing **Sokol / `sokol-shdc`** coverage ([Oct 2026 `sokol-shdc` audit](./sokol-shdc-oct-2026-fragment-storage-buffers-fibs-and-webgpu-bindings-2026.md)) with the Nov–Dec 2026 `sokol_gfx.h` dynamic-state and `sokol-shdc` shader-compiler changes. It also queues **Allegro `5.2.11.3`** (Feb 2026 ABI-regression patch) as a standalone follow-up for the C library track alongside [SDL3 `3.4`](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md), [raylib `6.2`](./raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md), and [SFML `3.1.0`](./sfml-30-to-310-2025-2026-cpp17-events-miniaudio-harfbuzz-sheenbidi-tls-qoi-and-opengl-wasm-limits-vs-sdl3-and-raylib-62-for-roc-arcade-2026.md).

## 1. Wicked Engine `0.72.x` – `0.72.156` (Dec 2, 2026)

### Architecture & Platform Profile (Verified Facts)

- **Repository & License:** MIT-licensed C++17 3D engine (with growing 2D workflows) maintained by `@turanszkij` at [github.com/turanszkij/wickedengine](https://github.com/turanszkij/wickedengine) ([releases](https://github.com/turanszkij/WickedEngine/releases)).
- **Graphics Backends:** Defaults to **DirectX 12** on Windows, **Vulkan** on Linux, and **Metal** on Apple systems (macOS, iOS); command-line flags include `vulkan`, `debugdevice`, `gpuvalidation`, `gpu_verbose`, and `igpu`. Console targets documented in README include Xbox Series X|S and PlayStation 5.
- **Physics & Scripting:** Replaced Bullet with **Jolt Physics** (reported on Hacker News / project notes as immediate performance gains); embeds **Lua** scripting (`Home` key console inside the Editor) and uses the native `.wiscene` scene/model format.
- **2026 Release Progression (verified from release notes & SteamDB):**
  - **`0.72.55` (Mar 8, 2026):** Volumetric cloud map support in raytraced effects/reflections, configurable environment-probe view distance & custom LOD, ocean rendered into environment probes, shadow-casting emitted particles in shadow-map mode, **Gaussian splat import & rendering**, and GPU sort switched to **radix sort**.
  - **May 13, 2026 (`3cffab6`):** Ocean underwater transition/lightshafts, iOS platform support, `SetTextureResolutionLimit()` for DDS loading, Lua platform-detection helpers, MSAA & resolution control for planar reflections, ocean caustics for all light types, editor selection-only/GUI-free screenshot modes, a new **2D workflow**, and 2D axis-locking for rigid bodies, ragdolls, and character controllers.
  - **Sep 29, 2026 (`df44c3d`):** Shadow rendering batches multiple lights for up to 16x cameras/viewports; occlusion culling extended to decals and probes (lights use CPU readback instead of predication, enabling Metal support and lower CPU overhead); `CopyBufferAsync` for large GPU uploads; `GetDeviceTextureMemoryRequirements` resource-aliasing improvements; Vulkan and surfel GI fixes; glTF vertex-color alpha fix; and **Linux SDL3 platform support** (note: README still lists SDL2 under Ubuntu CMake prerequisites — doc drift worth flagging).
  - **Nov 2, 2026 (`fc8385b`):** Video playback support for macOS/iOS, AAC audio for MP4 video, background-thread buffer creation for hair particle systems (reducing terrain grass CPU spikes), improved wire render mode z-biasing, and visibility compute shading fixes for planar reflections and AMD blended terrain materials.
  - **`0.72.156` (Dec 2, 2026, `accaa68`):** Latest packaged release (327 MB `Wicked.Engine.zip` with SHA-256 checksum published on GitHub Releases; docs updated per [SteamDB patchnotes](https://steamdb.info/patchnotes/27080995/)).

### Design Trade-Offs & Failure Modes

- **Strengths:** Clean MIT license with zero royalties, compact single-lead-author codebase, modern DX12/Vulkan/Metal RHI, Jolt physics, built-in visibility compute shading, surfel GI, Gaussian splats, and newly added 2D workflow + Linux SDL3 backend.
- **Limitations / Risks:** README/build-doc drift (SDL2 vs. SDL3 on Linux); no WebAssembly/WebGPU target documented in the core platform matrix (contrast with [Godot `4.8`](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md), [Sokol](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md), and [raylib `6.2`](./raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md)); large 327 MB binary zip distribution; and single-maintainer bus factor where game-specific tooling beyond rendering is largely DIY.
- **Cross-Platform / Wasm / Android Implications:** Not a drop-in browser/Wasm cartridge runtime for `ROC Arcade Catalog (#28437)` today; Android is absent from the listed README targets. Best evaluated as a **desktop/appliance 3D rendering reference** (specifically `CopyBufferAsync`, CPU-readback light occlusion culling for Metal parity, and `GetDeviceTextureMemoryRequirements` aliasing) or for standalone heavy 3D showcases.

## 2. Sokol & `sokol-shdc` Refresh (Aug – Dec 2026)

Building on our earlier [Sokol `sokol-shdc` Oct 2026 audit](./sokol-shdc-oct-2026-fragment-storage-buffers-fibs-and-webgpu-bindings-2026.md) and [Sokol Vulkan resource-views analysis](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md), the following upstream changes landed through late December 2026 (verified from [github.com/floooh/sokol](https://github.com/floooh/sokol) and [floooh/sokol-tools CHANGELOG](https://github.com/floooh/sokol-tools/blob/master/CHANGELOG.md)):

- **Dec 23, 2026 (`sokol_gfx.h`):** Added dynamic-state setters `sg_apply_stencil_ref()` and `sg_apply_blend_color()`, eliminating unnecessary pipeline-state-object (PSO) permutations when only stencil reference values or blend constant colors change between draw calls.
- **Aug 9, 2026 (`sokol_gfx.h`):** Added an **"unsealed" resource state** enabling more flexible population of immutable buffers and images before sealing them for rendering.
- **Nov 24, 2026 (`sokol-shdc`):** Fixed a **parallel build race condition** when multiple `sokol-shdc` invocations compile the same input shader concurrently (e.g., with distinct `--defines`) into Metal bytecode — intermediate temp files are now named after the **output** file rather than the input file.
- **Nov 23, 2026 (`sokol-shdc`):**
  - Added `@const [type] [name] [value]` tag injecting `int`, `uint`, and `bool` constants into both shader code and generated target-language host bindings.
  - Added experimental `int64_t` and `uint64_t` support for `glsl430`, `gles310es`, and `spirv_vk`.
  - Added **20 additional storage image pixel formats** (noted as potentially non-portable across all backends).
  - Now emits an explicit warning when the Metal compiler cannot be executed (previously silently fell back to MSL source code).
- **Nov 10, 2026 (`sokol-shdc`):** Raised maximum sampler count from `12` to `14` (tracking `floooh/sokol#1648`).
- **Build System & Language Bindings Context:** `sokol-tools` migrated from `fips` to `fibs` (Jan 16, 2026). Auto-generated bindings cover `sokol-zig`, `sokol-odin`, `sokol-nim`, `sokol-rust`, `sokol-d`, `sokol-jai`, and `sokol-c3`, while Wasm remains a first-class target across GLES3/WebGL2, GL 3.3, D3D11, Metal, and WebGPU.

## 3. Comparison Against ROC Arcade Host Options

| Dimension          | Wicked Engine `0.72.156`                     | Sokol / `sokol-shdc` (Dec 2026)                                 | Raylib `6.2`                                |
| ------------------ | -------------------------------------------- | --------------------------------------------------------------- | ------------------------------------------- |
| License            | MIT                                          | zlib/libpng (standalone C headers)                              | zlib/libpng                                 |
| Primary Role       | Full C++17 3D engine + editor + Lua          | Minimal cross-platform C/Wasm RHI & audio                       | Beginner-friendly 2D/3D C toolkit           |
| Backends           | DX12, Vulkan, Metal                          | GL 3.3, GLES3/WebGL2, D3D11, Metal, WebGPU, Vulkan (`spirv_vk`) | OpenGL, GLES3, software (`PLATFORM_MEMORY`) |
| Wasm / Web         | Not listed in core matrix                    | First-class (WebGL2/WebGPU, tiny footprint)                     | First-class (Emscripten)                    |
| Dec 2026 Highlight | `0.72.156` + SDL3 Linux + visibility compute | `sg_apply_stencil_ref`/`blend_color`, parallel `sokol-shdc` fix | CPU/GPU Image API parity + ROS audit        |

## 4. Concrete Relevance to `developing-today` Projects

- **ROC Arcade (`#28437`) & `id` / `Super` / `Fleet` Hosts:** Sokol's Dec 2026 `sg_apply_stencil_ref()` / `sg_apply_blend_color()` cut PSO churn for 2D UI masking, CRT/overlay fades, and arcade attract-mode transitions, while the Nov 24 `sokol-shdc` output-named temp-file fix directly unblocks parallel Nix/CI shader matrix builds targeting `spirv_vk`, WGSL, and Metal simultaneously.
- **Shader Contract Hardening:** Adopting `sokol-shdc`'s `@const` tag removes duplicated magic numbers between Roc/Zig/Rust host code and WGSL/SPIR-V shaders; treating the Metal-compiler warning as a CI error prevents silent MSL-source fallbacks on Apple targets.
- **Wicked Engine Reference Value:** Even without adopting Wicked Engine as a cartridge host, its CPU-readback light occlusion culling pattern (replacing GPU predication for Metal portability) and `CopyBufferAsync` upload path provide clean benchmarks and design references for any future 3D Launchpad/Fleet visualization host.

## 5. Newly Queued Follow-Ups

1. **Allegro `5.2.11.3` (Feb 9, 2026, [liballeg.org](https://liballeg.org/)):** Fixes an ABI regression introduced in `5.2.11.0`, following `5.2.11` (Dec 24, 2025: SDL controller DB gamepad subsystem + initial macOS OpenGL 3+), OpenMPT replacing DUMB as the default audio module handler (`5.2.10.0`), and Allegro 4 split to its own repo (Apr 20, 2025). Queue for a dedicated ABI-stability & retro-C-host comparison alongside SDL3 and raylib `6.2`.
2. **`floooh/fibs` build tool:** Evaluate whether `fibs` (fips 2.0) introduces any Nix packaging friction when building `sokol-shdc` for reproducible Roc Arcade CI toolchains.
3. **Wicked Engine Linux SDL3 README drift:** Verify CMake option flags for SDL3 vs. SDL2 in `turanszkij/WickedEngine` before building Linux test binaries.

## 6. Sources

- Wicked Engine repository & README: https://github.com/turanszkij/wickedengine
- Wicked Engine releases (`0.72.55` – `0.72.156`): https://github.com/turanszkij/WickedEngine/releases
- Wicked Engine `0.72.156` SteamDB patchnotes (Dec 2, 2026): https://steamdb.info/patchnotes/27080995/
- Sokol repository (Dec 23, 2026 dynamic-state update): https://github.com/floooh/sokol
- `sokol-tools` CHANGELOG (Nov 23–24, 2026 & Aug–Oct 2026): https://github.com/floooh/sokol-tools/blob/master/CHANGELOG.md
- Allegro official site (`5.2.11.3`, Feb 9, 2026): https://liballeg.org/
- Cross-linked catalog entries:
  - [sokol-shdc-oct-2026-fragment-storage-buffers-fibs-and-webgpu-bindings-2026.md](./sokol-shdc-oct-2026-fragment-storage-buffers-fibs-and-webgpu-bindings-2026.md)
  - [sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md)
  - [godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)
  - [raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md](./raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md)
  - [sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
  - [sfml-30-to-310-2025-2026-cpp17-events-miniaudio-harfbuzz-sheenbidi-tls-qoi-and-opengl-wasm-limits-vs-sdl3-and-raylib-62-for-roc-arcade-2026.md](./sfml-30-to-310-2025-2026-cpp17-events-miniaudio-harfbuzz-sheenbidi-tls-qoi-and-opengl-wasm-limits-vs-sdl3-and-raylib-62-for-roc-arcade-2026.md)
