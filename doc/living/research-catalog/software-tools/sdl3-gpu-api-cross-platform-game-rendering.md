# SDL3 GPU API (`SDL_GPU`) & Cross-Platform Game Rendering Architecture

- **Slug**: `sdl3-gpu-api-cross-platform-game-rendering`
- **Category**: `software-tools`
- **Lane**: `lane-1` (`games-and-engines`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`, `#28437`
- **Related Items**:
  - [SDL_shadercross & SPIR-V Shader Transpilation](./sdl-shadercross-spirv-transpilation.md)
  - [CPS-1 / CPS-2 & Neo Geo MVS Arcade Hardware Architecture](../topics-concepts/retro-arcade-hardware-cps1-cps2-neogeo-mvs-architecture.md)
  - [Deterministic Replay Overlays](../topics-concepts/deterministic-replay-overlays.md)
  - [AccessKit & ARIA Canvas Accessibility](./accesskit-aria-canvas.md)

## 1. Executive Summary

Introduced in **SDL 3.2.0** and expanded in **SDL 3.4.0** (adding `SDL_GPUVulkanOptions`), the **SDL3 GPU API (`SDL_GPU`)** is SDL's first-party, modern, explicit 3D rendering and compute abstraction over **Vulkan**, **Direct3D 12**, **Metal**, and **WebGPU** (plus NDA console forks). Unlike OpenGL's implicit global state machine, `SDL_GPU` models modern command buffers, explicit render/copy/compute passes, immutable pipeline state objects (PSOs), and explicit transfer buffers—while eliminating the ~1,000-line bootstrap boilerplate of raw Vulkan or D3D12.

For `developing-today/code`, `SDL_GPU` is a prime candidate for native desktop/Android/handheld **Roc Arcade** and **Launchpad** hosts when C-ABI simplicity and tight binary size matter more than a full Rust engine stack like Bevy/`wgpu`.

## 2. Core Architecture & API Surface

### Device Creation & Backend Selection

Applications initialize `SDL_GPU` via `SDL_CreateGPUDevice(format_flags, debug_mode, name)` or `SDL_CreateGPUDeviceWithProperties(props)`:

- **Supported backend names** ([SDL3/SDL_CreateGPUDevice](https://wiki.libsdl.org/SDL3/SDL_CreateGPUDevice)): `"vulkan"`, `"direct3d12"`, `"metal"`, `"webgpu"`, or `NULL` to let SDL select the optimal platform driver.
- **Explicit non-goal — No OpenGL backend**: Per [SDL3/FAQDevelopment](https://wiki.libsdl.org/SDL3/FAQDevelopment), `SDL_GPU` deliberately does **not** run on OpenGL/OpenGL ES/WebGL. Legacy hardware requires SDL's 2D `SDL_Renderer` or a separate OpenGL fallback.
- **Vulkan feature tuning (SDL 3.4.0+)**: `SDL_GPUVulkanOptions` ([SDL3/SDL_GPUVulkanOptions](https://wiki.libsdl.org/SDL3/SDL_GPUVulkanOptions)) lets apps request Vulkan 1.1/1.2+ and opt into extra device/instance extensions beyond SDL's minimal Vulkan 1.0 baseline.
- **Windows D3D12 Agility SDK**: `SDL_CreateGPUDeviceWithProperties` supports specifying a relative path to the D3D12 Agility SDK DLL (placed in a subdirectory, not alongside the `.exe` per Microsoft guidance) to unlock newer D3D12 features on older Windows builds ([SDL3/SDL_CreateGPUDeviceWithProperties](https://wiki.libsdl.org/SDL3/SDL_CreateGPUDeviceWithProperties)).

### Command Buffers, Passes & Synchronization

1. **Command Buffer Lifecycle**: Acquire a command buffer (`SDL_AcquireGPUCommandBuffer`), record copy passes (`SDL_BeginGPUCopyPass`), render passes (`SDL_BeginGPURenderPass`), or compute passes (`SDL_BeginGPUComputePass`), and submit (`SDL_SubmitGPUCommandBuffer`).
2. **Resource Hazards**: `SDL_GPU` automatically inserts backend barriers/transitions between passes, removing the most error-prone part of Vulkan (`vkCmdPipelineBarrier`) while preserving explicit pass boundaries.
3. **Shader Formats**: `SDL_GPU` does not ship an embedded shader compiler in core SDL3; apps supply backend-native bytecode (`SPIR-V` for Vulkan, `DXIL` for D3D12, `MSL`/`metallib` for Metal) or pair with [`SDL_shadercross`](./sdl-shadercross-spirv-transpilation.md) to compile HLSL/SPIR-V offline or at runtime.

## 3. `SDL_GPU` vs. `wgpu` vs. Raw Vulkan/Metal/D3D12

| Dimension             | `SDL_GPU` (SDL 3.2+)                                       | `wgpu` (Rust / `wgpu-native`)                  | Raw Vulkan / Metal / D3D12      |
| --------------------- | ---------------------------------------------------------- | ---------------------------------------------- | ------------------------------- |
| **ABI & Embedding**   | Pure C ABI; trivial FFI from Roc, Zig, C, Rust             | Rust-native; C ABI via `wgpu-native`           | Platform-specific C/Obj-C++/COM |
| **Shader Pipeline**   | External (`SPIR-V` / `DXIL` / `MSL` via `SDL_shadercross`) | Built-in `naga` (`WGSL` / `SPIR-V` / `GLSL`)   | Per-backend toolchains          |
| **Windowing & Input** | Unified in SDL3 (window, gamepad, audio, HID)              | Requires `winit` + separate input/audio crates | Fully DIY                       |
| **Web / Wasm Story**  | `"webgpu"` driver emerging; Emscripten integration         | First-class WebGPU + WebGL2 fallback           | None                            |
| **Android Reach**     | Vulkan-only; disable optional features for wide reach      | Vulkan + GLES3 fallback                        | Vulkan / GLES3                  |
| **Binary Footprint**  | Small C library (~1–2 MB shared/static)                    | Larger Rust binary + `naga` compiler           | Minimal runtime, huge app code  |

_Fact vs. assessment_: Backend lists, Android Vulkan feature flags, and the absence of an OpenGL backend are verified from official SDL3 wiki docs. Binary-size and FFI ergonomics comparisons are engineering assessments based on C vs. Rust/Naga packaging.

## 4. Failure Modes & Platform Gotchas

1. **Android Vulkan Feature Fragmentation**: Official SDL3 guidance ([SDL3/FAQDevelopment](https://wiki.libsdl.org/SDL3/FAQDevelopment), [SDL3/SDL_CreateGPUDeviceWithProperties](https://wiki.libsdl.org/SDL3/SDL_CreateGPUDeviceWithProperties)) warns that enabling optional Vulkan features (e.g., `SDL_PROP_GPU_DEVICE_CREATE_FEATURE_ANISOTROPY_BOOLEAN` or non-zero `first_instance` indirect draw support) narrows Android device compatibility; broad Android reach requires explicitly disabling optional Vulkan features at device creation.
2. **Shader Binding Slot Conventions**: `SDL_GPU` enforces strict descriptor set / register slot conventions across SPIR-V, DXIL, and MSL (e.g., vertex uniform/storage/sampler set indices differ from fragment set indices). Mismatched bindings cause silent black frames or validation crashes unless validated with `debug_mode = true` and `SDL_shadercross`.
3. **No WebGL2 Fallback**: For browsers without WebGPU (older mobile Safari or locked-down corporate Chromium), `SDL_GPU` alone cannot fall back to WebGL2; web-first Roc Arcade builds still need either `wgpu`'s GLES/WebGL2 backend or a lightweight Canvas2D/WebGL2 host.

## 5. Cross-Platform, Wasm & Android Implications

- **Single C-ABI Host for Roc**: Because Roc compiles to native object files and Wasm modules with a lean C-ABI host interface, an `SDL3` + `SDL_GPU` host gives Roc games native windowing, gamepad/HID, audio, and modern GPU rendering in one dependency.
- **Android Packaging**: Disable optional Vulkan features via `SDL_CreateGPUDeviceWithProperties` by default in `developing-today/code` mobile profiles so mid-range Android GPUs (Mali/Adreno) initialize reliably.
- **Offline Shader Compilation in Nix**: Pre-compile shaders with `SDL_shadercross` inside a Nix derivation (`SPIR-V` + `DXIL` + `MSL`) so runtime builds ship zero shader-compiler weight.

## 6. Concrete Relevance to `developing-today/code`

- **ROC Arcade Native Host (`#28437`)**: Evaluate `SDL3` (`SDL_GPU` + `SDL_AudioStream` + `SDL_Gamepad`) as the canonical native desktop/handheld/Android host for Roc Arcade games, paired with a WebGPU/Canvas2D browser host.
- **2D Retro Shaders**: Use `SDL_GPU` compute/fragment passes with pre-compiled SPIR-V/MSL/DXIL CRT and integer-scaling shaders rather than legacy OpenGL `SDL_Renderer` hacks.
- **Nix Reproducibility**: Pin SDL3 (>= 3.4.0 for `SDL_GPUVulkanOptions`) and `SDL_shadercross` in our Nix flake so Linux/macOS/Windows/Android builds share identical shader bytecode.

## 7. Primary Citations

- SDL3 Wiki, [CategoryGPU — 3D Rendering and GPU Compute](https://wiki.libsdl.org/SDL3/CategoryGPU)
- SDL3 Wiki, [SDL_CreateGPUDevice](https://wiki.libsdl.org/SDL3/SDL_CreateGPUDevice)
- SDL3 Wiki, [SDL_CreateGPUDeviceWithProperties](https://wiki.libsdl.org/SDL3/SDL_CreateGPUDeviceWithProperties)
- SDL3 Wiki, [SDL_GPUVulkanOptions (SDL 3.4.0+)](https://wiki.libsdl.org/SDL3/SDL_GPUVulkanOptions)
- SDL3 Wiki, [FAQDevelopment — GPU API & Android Vulkan](https://wiki.libsdl.org/SDL3/FAQDevelopment)
- GitHub (`libsdl-org`), [SDL_shadercross Repository](https://github.com/libsdl-org/SDL_shadercross)
