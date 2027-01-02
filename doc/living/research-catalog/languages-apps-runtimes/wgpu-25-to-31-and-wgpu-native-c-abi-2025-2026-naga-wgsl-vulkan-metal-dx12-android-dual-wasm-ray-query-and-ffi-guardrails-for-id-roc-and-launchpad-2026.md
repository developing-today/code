# `wgpu` 25 to 31.0.1 & `wgpu-native` C-ABI (2025–2026): `wgpu-core`, `wgpu-hal`, Naga WGSL, Vulkan/Metal/D3D12/Android, Dual WebGPU+WebGL2 Wasm, Ray Query, and Cross-Language FFI Guardrails

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Tracking Issue**: `Refs #20785`
- **Target Projects**: `id`, `launchpad`, `roc-arcade` (`#28437`), Rust/Zig/Roc GPU & UI hosts
- **Last Verified**: 2027-01-02
- **Status**: Active research reference (static audit complete; producer-side)

## Executive Summary

**`wgpu`** ([Docs.rs `wgpu 31.0.1`](https://docs.rs/crate/wgpu/latest), dual-licensed MIT OR Apache-2.0) has become the default safe, pure-Rust cross-platform GPU graphics and compute runtime across desktop, Android, and WebAssembly. Built around the W3C **WebGPU** standard (which reached universal browser availability across Chrome, Firefox 141+, and Safari 26+ by November 2025), `wgpu` layers an ergonomic Rust API over **`wgpu-core`** (validation, resource tracking, and FFI boundary), **`wgpu-hal`** (hardware abstraction over Vulkan via `ash`, Metal via `objc2-metal`, Direct3D 12 via `windows`, and best-effort OpenGL 3.3 / GLES 3.0 via `glow`), and **`naga`** (in-house WGSL/SPIR-V/MSL/HLSL/GLSL shader translator). It underpins Firefox, Servo, Deno, Bevy `0.20`, [Slint 1.18](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md), [CubeCL](./cubecl-011-to-012-and-cubek-2025-2026-rust-2024-multi-backend-gpu-compute-jit-pliron-ir-wgpu-cuda-metal-cpu-simd-and-nix-tradeoffs-vs-faer-and-openblas-2026.md), and Linebender Vello.

Between April 2025 (`wgpu 25.0`) and late 2026 (`30.0.2` on November 12, 2026, MSRV `1.87`; `31.0.1` current on Docs.rs), `wgpu` maintained a ~quarterly breaking major-release cadence, dropped D3D11, expanded `EXPERIMENTAL_RAY_QUERY` (BLAS/TLAS) across Vulkan, DX12 Tier 1.1 / SM 6.5, and capable Metal devices, tightened Naga WGSL feature gating (`enable wgpu_f64;` per `gfx-rs/wgpu#10982`), and matured dual-backend Wasm builds (WebGPU + WebGL2 fallback in one `.wasm`). For `developing-today/code`, `wgpu` is the strongest unified GPU substrate for `id`, `launchpad`, and `roc-arcade` — provided downstream crates **encapsulate `wgpu` behind an internal renderer facade** and enforce strict binding generation when crossing the **`wgpu-native`** (`webgpu.h` + `wgpu.h`) C-ABI from Zig, Roc, or Kotlin/Native.

## Layered Architecture & Backend Matrix

Verified against [`wgpu 31.0.1`](https://docs.rs/crate/wgpu/latest), [`wgpu-hal 30.0.2`](https://docs.rs/crate/wgpu-hal/latest), [WebGPU browser support](https://en.wikipedia.org/wiki/WebGPU), and [Bright Coding's `wgpu` architecture overview](https://www.blog.brightcoding.dev/2025/09/30/cross-platform-rust-graphics-with-wgpu-one-api-to-rule-vulkan-metal-d3d12-opengl-webgpu):

| Layer / Crate                       | Role                                                                             | Key Dependencies & Notes (`30.0.2`–`31.0.1`)                                                                                                                                             |
| :---------------------------------- | :------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`wgpu`**                          | Safe, idiomatic Rust WebGPU API (`unsafe_code = "forbid"` friendly for callers)  | Dispatches to `wgpu-core` natively or WebGPU/WebGL2 on `wasm32-unknown-unknown`.                                                                                                         |
| **`wgpu-core`**                     | State validation, automatic barrier inference, resource tracking, FFI host layer | Designed for FFI consumption by Firefox Gecko and **`wgpu-native`**; omitted entirely in WebGPU-only `.wasm` builds.                                                                     |
| **`wgpu-hal`**                      | Unsafe low-level backend abstraction                                             | Vulkan (`ash ^0.38`, `gpu-allocator ^0.28`), Metal (`objc2-metal ^0.3.2`), Direct3D 12 (`windows ^0.62`, `mach-dxcompiler-rs`), GL/GLES (`glow ^0.17`, `khronos-egl ^6`). D3D11 removed. |
| **`naga`** + **`wgpu-naga-bridge`** | Shader IR & cross-compiler (WGSL, SPIR-V, GLSL → SPIR-V/MSL/HLSL/GLSL/WGSL)      | Tracks WGSL spec; gates extensions explicitly (`enable wgpu_ray_query;`, `enable wgpu_f64;` per [`gogpu/naga` changelog](https://github.com/gogpu/naga/blob/main/CHANGELOG.md)).         |
| **`wgpu-native`**                   | C-ABI dynamic/static library (`webgpu.h` + `wgpu.h` extras)                      | ~170 C functions bridging `wgpu-core` to C/C++, Zig, Roc, Mojo, and Kotlin/Native (`wgpu4k`).                                                                                            |

## 2025–2026 Milestones, Benchmarks & Binary Size Trade-Offs

### Release Cadence & Feature Evolution (`25.0` → `31.0.1`)

- **Quarterly Breaking Releases**: `wgpu` ships a new breaking major version roughly every three months (`25.0` in April 2025 through `30.0` in July 2026, `30.0.2` in November 2026, and `31.0.1` in late 2026) ([Shuyi Engine ADR-0136](https://github.com/ibasho-corp/shuyi-engine/blob/main/docs/adr/0136-replacing-macroquad-winit-wgpu-and-wasm-bindgen.md), [FAUN 2026 Toolkit Review](https://faun.dev/toolbox/wgpu-vs-zluda/)).
- **Hardware Ray Query (`EXPERIMENTAL_RAY_QUERY`)**: Introduced with BLAS/TLAS acceleration structures in `wgpu 27` (Vulkan), expanded in `30.0.2` to Direct3D 12 (Raytracing Tier 1.1, Shader Model 6.5) and capable Metal devices, exposed in Naga WGSL via `enable wgpu_ray_query;`. Unavailable on WebGPU and WebGL2.
- **Native Footprint & Wasm Size Trade-Offs** (measured in [Shuyi Engine ADR-0136](https://github.com/ibasho-corp/shuyi-engine/blob/main/docs/adr/0136-replacing-macroquad-winit-wgpu-and-wasm-bindgen.md)):
  - **Native**: Adding `wgpu` + `winit` adds roughly `~5.4 MB` to a minimal native binary.
  - **WebAssembly (WebGPU-only)**: Near-zero overhead because `wgpu-core` and `naga` are stripped out and calls forward straight to browser WebGPU.
  - **WebAssembly (Dual WebGPU + WebGL2 fallback)**: Bundling both in one `.wasm` adds roughly `~1.0 MB` gzipped, which remains necessary in 2026 because WebGPU is still disabled by default in Chrome and Firefox on many Linux desktops.

## Failure Modes, Cross-Platform & `wgpu-native` C-ABI Traps

1. **`wgpu-native` C-ABI Drift & Lifetime Hazards**: Real-world 2026 non-Rust bindings ([Modular `wgpu-mojo` postmortem](https://forum.modular.com/t/wgpu-mojo-wgpu-native-bindings/2957), [XEngine notices](https://github.com/FlameskyDexive/XEngine/blob/main/THIRD_PARTY_NOTICES.md)) highlight three recurring DLL-boundary traps across the ~170 `webgpu.h` / `wgpu.h` functions:
   - **Silent Enum Shifts**: Enum discriminants shifted between `v27` and `v29` without compile errors in hand-written bindings—always auto-generate bindings directly from the vendored `webgpu.h` + `wgpu.h` headers in CI.
   - **`WGPUStringView` Dangling Lifetimes**: Pointer+length string views require caller-owned buffers to outlive the FFI call (especially dangerous in languages with eager/ASAP destruction or arena drops).
   - **Opaque Handle Aliasing**: Wrap `WGPU*` opaque pointers in distinct newtypes to prevent passing a `WGPUBuffer` where a `WGPUTexture` is expected.
2. **Android Vulkan & Lifecycle Resumption**: On Android, `wgpu` targets Vulkan (with GLES 3.0 fallback) using `ndk-sys` and `android_system_properties`, and surfaces must be recreated cleanly on `Resumed`/`Suspended` lifecycle transitions alongside [`winit`](./winit-031-beta5-dec-2026-modular-workspace-split-dyn-window-user-wake-up-unified-pointer-events-android-activity-ime-gaps-and-wingy-fork-for-id-and-roc-arcade-2026.md) (`RequestDeviceError { inner: Core(Device(Lost)) }` tracked in [`gfx-rs/wgpu#10244`](https://github.com/gfx-rs/wgpu/issues/10244)).
3. **`wasm-bindgen-cli` Exact Version Lock**: Because `wgpu` and `winit` rely on [`wasm-bindgen`](./wasm-bindgen-02104-to-02131-post-rustwasm-jspi-tokio-local-event-loop-generic-mono-and-wasm-pack-deconstruction-2026.md) (`^0.2.127` in `wgpu-hal 30.0.2`), Nix/CI pipelines must pin `wasm-bindgen-cli` to the exact `Cargo.lock` patch version.
4. **Windows MinGW/GNU CI Gap**: `wgpu`'s D3D12 backend loads DXC/FXC at runtime and can build on `x86_64-pc-windows-gnu`, but upstream CI validates MSVC only.
5. **Vs. Google Dawn / Skia Graphite**: [Google Dawn / Skia Graphite](./google-skia-graphite-and-rust-migration-2025-2026-dawn-webgpu-backend-fontations-skrifa-android-18-rust-png-codec-graphics-cves-and-vs-vello-impeller-for-id-and-launchpad-2026.md) offers C++ Tint and Chrome-aligned WebGPU extensions (e.g., 64-bit atomic min/max, Dawn stability versioning), whereas `wgpu` eliminates C++ toolchain friction in Cargo/Nix workspaces. For advanced shader authoring (autodiff, multi-target IR), [Khronos Slang](./khronos-slang-2025-2026-v2026-llvm21-ir-backend-libslang-compiler-dll-abi-rename-wgsl-spirv-autodiff-and-vs-wgpu-naga-cubecl-rust-gpu-for-id-and-roc-2026.md) can compile down to WGSL/SPIR-V for `wgpu`.

## Concrete Relevance to `developing-today/code`

1. **Isolate `wgpu` Behind an Internal Renderer Crate**: Never expose `wgpu` or `winit` types in public `id` or `roc-arcade` crate signatures so quarterly `wgpu` major upgrades (`30` → `31` → `32`) remain a single-crate Dependabot/Nix update.
2. **Ship Dual WebGPU+WebGL2 Wasm for `roc-arcade` & `launchpad`**: Accept the `~1.0 MB` gzipped fallback budget for default web builds so Linux Chrome/Firefox users without WebGPU enabled still boot cleanly; reserve WebGPU-only `.wasm` builds for size-critical micro-apps.
3. **Auto-Generate `wgpu-native` Bindings for Zig/Roc Hosts**: If a Zig-based Roc platform links `wgpu-native` (`webgpu.h` + `wgpu.h`), generate bindings directly from pinned headers in Nix and add an ABI enum-value smoke test to prevent silent `v27`→`v29`-style discriminant drift.

## Related Research Catalog Entries

- [CubeCL 0.11–0.12 & CubeK: Rust Multi-Backend GPU Compute over `wgpu`, CUDA & Metal](./cubecl-011-to-012-and-cubek-2025-2026-rust-2024-multi-backend-gpu-compute-jit-pliron-ir-wgpu-cuda-metal-cpu-simd-and-nix-tradeoffs-vs-faer-and-openblas-2026.md)
- [Khronos Slang (2025–2026): WGSL/SPIR-V, Autodiff & Comparison vs. `wgpu`/Naga and `rust-gpu`](./khronos-slang-2025-2026-v2026-llvm21-ir-backend-libslang-compiler-dll-abi-rename-wgsl-spirv-autodiff-and-vs-wgpu-naga-cubecl-rust-gpu-for-id-and-roc-2026.md)
- [`winit` 0.31-beta5: Modular Split, Android Activity & Pointer Events](./winit-031-beta5-dec-2026-modular-workspace-split-dyn-window-user-wake-up-unified-pointer-events-android-activity-ime-gaps-and-wingy-fork-for-id-and-roc-arcade-2026.md)
- [Slint 1.16–1.18: Rust Declarative UI with `wgpu 30` & Vello Renderer](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
- [`wasm-bindgen` 0.2.104–0.2.131: JSPI, Tokio Local Event Loop & `wasm-pack`](./wasm-bindgen-02104-to-02131-post-rustwasm-jspi-tokio-local-event-loop-generic-mono-and-wasm-pack-deconstruction-2026.md)
- [Google Skia Graphite & Dawn WebGPU Backend vs. Vello & Impeller](./google-skia-graphite-and-rust-migration-2025-2026-dawn-webgpu-backend-fontations-skrifa-android-18-rust-png-codec-graphics-cves-and-vs-vello-impeller-for-id-and-launchpad-2026.md)

## Sources

- [`wgpu 31.0.1` Crate Documentation (Docs.rs)](https://docs.rs/crate/wgpu/latest)
- [`wgpu-hal 30.0.2` Crate Documentation & Backend Dependency Tree (Docs.rs)](https://docs.rs/crate/wgpu-hal/latest)
- [Wikipedia — WebGPU Browser & Specification Timeline](https://en.wikipedia.org/wiki/WebGPU)
- [Shuyi Engine ADR-0136 — Replacing Macroquad with `winit`, `wgpu 30.0.2`, and `wasm-bindgen` (Dec 2026)](https://github.com/ibasho-corp/shuyi-engine/blob/main/docs/adr/0136-replacing-macroquad-winit-wgpu-and-wasm-bindgen.md)
- [Bright Coding — Cross-Platform Rust Graphics with `wgpu` Architecture Overview](https://www.blog.brightcoding.dev/2025/09/30/cross-platform-rust-graphics-with-wgpu-one-api-to-rule-vulkan-metal-d3d12-opengl-webgpu)
- [FAUN — `wgpu` vs. ZLUDA GPU Programming Toolkits Review (2026)](https://faun.dev/toolbox/wgpu-vs-zluda/)
- [`gogpu/naga` CHANGELOG — `enable wgpu_f64;` (`gfx-rs/wgpu#10982`, Dec 2026)](https://github.com/gogpu/naga/blob/main/CHANGELOG.md)
- [Modular Forum — `wgpu-native` C-ABI Binding Lessons (`WGPUStringView`, Enum Shifts, Opaque Handles)](https://forum.modular.com/t/wgpu-mojo-wgpu-native-bindings/2957)
- [XEngine — `wgpu-native` & `webgpu.h` Header Provenance](https://github.com/FlameskyDexive/XEngine/blob/main/THIRD_PARTY_NOTICES.md)
- [`gfx-rs/wgpu` Issue `#10244` — Android `wgpu 30.0.0` + `winit` Device Lost](https://github.com/gfx-rs/wgpu/issues/10244)
