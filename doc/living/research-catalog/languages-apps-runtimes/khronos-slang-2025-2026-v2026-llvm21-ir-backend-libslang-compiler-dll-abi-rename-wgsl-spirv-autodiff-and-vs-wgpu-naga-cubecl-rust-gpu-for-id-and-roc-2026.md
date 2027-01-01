# Khronos Slang (2025–2026, `v2026.1`–`v2026.23.1`): Direct LLVM 21.1.2 IR Target, `libslang-compiler` / `slang-compiler.dll` ABI Rename, SPIR-V / WGSL / Metal Portability, Autodiff, and Comparison vs. WGSL/WESL, CubeCL & `rust-gpu`

- **Catalog Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Batch ID**: `research-library-lane3-b185-v1`
- **Program Refs**: `Refs #20785`
- **Last Verified**: 2026-12-30
- **Status**: Verified primary-source compiler, DLL/ABI & 2025–2026 release synthesis

## 1. Executive Summary

Originally created at NVIDIA (2017) and transferred to open governance under the **Khronos Group Slang Initiative** on November 21, 2024 (Apache-2.0 with Khronos IP Framework ratification), **Slang** (`shader-slang/slang`) has rapidly become the primary cross-API shading language and multi-target GPU compiler in the Vulkan SDK (`>= 1.3.2`) and modern graphics pipelines ([Khronos Press Release](https://www.khronos.org/news/press/khronos-group-launches-slang-initiative-hosting-open-source-compiler-contributed-by-nvidia); [4D Pipeline Guide, Dec 2025](https://blog.4dpipeline.com/entering-the-slang-ecosystem-a-newcomers-guide-for-graphics-teams)). Across **2025 and 2026** (reaching **`v2026.23.1`** by December 2026, shipping both `slangc` and the `slangd` LSP server), Slang expanded far beyond HLSL-style shader translation into a modular, statically checked, differentiable GPU/CPU compiler ([Mason Registry — `v2026.23.1`](https://mason-registry.dev/registry/list?search=harper-ls); [shader-slang/slang](https://github.com/shader-slang/slang)).

For **`developing-today/code`** (`id`, `launchpad`, **Roc**, Rust/Zig FFI, Android Vulkan, and WebGPU/Wasm), four 2026 developments stand out:

1. **Breaking Dynamic-Library / DLL ABI Rename (Q4 2026, `#9203`, PR `#14733`)**: Slang is removing its legacy `libslang.so` / `libslang.dylib` symlinks and Windows `slang.dll` proxy (`SLANG_ENABLE_SLANG_PROXY` / `RegenerateDllExports.cmake`) at the end of 2026, standardizing all FFI and dynamic linkers onto **`libslang-compiler`** (`libslang-compiler.so` / `slang-compiler.dll`) ([GitHub Issue `#9203`](https://github.com/shader-slang/slang/issues/9203)).
2. **Direct LLVM 21.1.2 IR Target & CPU Kernel Coverage (`v2026.13+`)**: An experimental backend emits LLVM IR directly from Slang IR (upgraded from LLVM 14.0.6 to **LLVM 21.1.2**, `#8960`/`#8737`), removing system C++ compiler dependencies for CPU kernels and enabling `slangc v2026.13+` to precompile shaders into directly callable native `.so`/`.dll` CPU kernels with code coverage ([Issue `#9531`](https://github.com/shader-slang/slang/issues/9531); [Context7 — Shader Slang](https://context7.com/shader-slang/slang)).
3. **Single-Source Cross-API Compilation & WebAssembly Host Support**: Slang compiles one modular codebase (modules, pre-checked generics, interfaces/traits, and first-class forward/backward automatic differentiation) to **SPIR-V (Vulkan)**, **WGSL (WebGPU)**, **MSL (Metal)**, **HLSL/DXIL (D3D12/D3D11)**, **GLSL**, **CUDA/PTX**, and **CPU**, while the Slang compiler library itself builds natively for **Windows, Linux, macOS, and WebAssembly** ([shader-slang/slang](https://github.com/shader-slang/slang); [Slang User Guide](http://shader-slang.org/slang/user-guide/get-started)).
4. **First-Class Neural & Subgroup Compute (`neural.slang`, CUDA 13.0, Strict SPIR-V)**: 2026 releases added generic compute workgroup sizes (`#9245`), the experimental `neural.slang` inline MLP module (`#8602`), expanded cross-target subgroup/wave prefix scans (`#9319`), and strict Vulkan SPIR-V validation (`#9341`/`#8752`) ([Issue `#9531`](https://github.com/shader-slang/slang/issues/9531)).

## 2. Compiler Architecture, Language Model & 2025–2026 Milestones

Slang separates shader authoring from target API lowering using a dedicated **Slang IR** with offline separate compilation of `.slang-module` artifacts and runtime/link-time specialization ([shader-slang/slang](https://github.com/shader-slang/slang)).

| Subsystem / Feature | Architecture & 2025–2026 Evolution (Verified) | Operational / Performance Impact |
| :--- | :--- | :--- |
| **Modules, Generics & Interfaces** | Pre-checked generics (traits/interfaces) compiled separately to Slang IR; Q4 2025–2026 switched link-time types to symbol aliases instead of wrapper synthesis (`#8603`) and reworked dynamic dispatch with type-flow analysis (`#7968`, `#9273`) | Eliminates C-preprocessor `#ifdef` permutation explosions and cascading template errors; faster link-time specialization ([Issue `#9531`](https://github.com/shader-slang/slang/issues/9531)) |
| **Multi-Backend Lowering** | Direct codegen to SPIR-V (Vulkan), WGSL (WebGPU), MSL (Metal), HLSL/DXIL (D3D), GLSL (OpenGL), CUDA 13.0/PTX (WMMA `#9239`/`#8868`), and CPU/LLVM IR; preserves readable identifiers on textual targets | Single shader codebase across Android Vulkan, macOS/iOS Metal, browser WebGPU, and desktop D3D12 ([Slang User Guide](http://shader-slang.org/slang/user-guide/get-started)) |
| **Direct LLVM 21.1.2 IR Backend** | Experimental Slang IR -> LLVM IR backend upgraded from LLVM 14.0.6 to **21.1.2** (`#8960`/`#8737`); `slangc v2026.13+` supports directly callable CPU `.so`/`.dll` kernels with coverage | Removes external C++ toolchain dependency for CPU fallback/testing; enables deterministic CPU unit testing and coverage of GPU shaders ([Issue `#9531`](https://github.com/shader-slang/slang/issues/9531); [Context7](https://context7.com/shader-slang/slang)) |
| **DLL / Shared Library ABI (`#9203`)** | Q4 2026 removes `SLANG_ENABLE_SLANG_PROXY`, Unix `libslang.so`/`.dylib` symlinks, and Windows `slang.dll` proxy; standardizes on **`libslang-compiler`** / **`slang-compiler.dll`** (PR `#14733`) | Breaks build scripts/FFI loaders hardcoding `-lslang` or `slang.dll`; simplifies Nix/packaging and eliminates proxy-DLL export regeneration ([Issue `#9203`](https://github.com/shader-slang/slang/issues/9203)) |
| **Automatic Differentiation & `neural.slang`** | Built-in forward- and reverse-mode autodiff across arbitrary control flow and dynamic dispatch; `slangtorch` PyTorch bridge; experimental `neural.slang` MLP module (`#8602`) | Enables differentiable rendering, learned shaders, and inline neural inference without splitting graphics and ML pipelines ([Khronos Press Release](https://www.khronos.org/news/press/khronos-group-launches-slang-initiative-hosting-open-source-compiler-contributed-by-nvidia); [Issue `#9531`](https://github.com/shader-slang/slang/issues/9531)) |
| **Diagnostics & Build Performance** | Decoupled `-separate-debug-info` compilation speedups (`#8670`/`#8680`), deduplicated capability sets (`#8829`/`#9407`), and `slangd` LSP server (`v2026.23.1`) | Cuts debug-build shader compile times and memory footprint in large monorepos ([Issue `#9531`](https://github.com/shader-slang/slang/issues/9531); [Mason Registry](https://mason-registry.dev/registry/list?search=harper-ls)) |

### 2.1 Incremental HLSL/GLSL Migration & Production Validation

Unlike greenfield shader languages that demand full rewrites, Slang ingests existing HLSL (and most GLSL via its compatibility module) directly. Production adoption cited by Khronos and industry teams includes:
- **Valve (Source 2)**: Compiled the entire production Source 2 HLSL shader codebase (powering *Dota 2*, *Half-Life: Alyx*, and *Counter-Strike 2*) with Slang while modifying only ~10 lines of code ([Khronos Press Release](https://www.khronos.org/news/press/khronos-group-launches-slang-initiative-hosting-open-source-compiler-contributed-by-nvidia); [4D Pipeline](https://blog.4dpipeline.com/entering-the-slang-ecosystem-a-newcomers-guide-for-graphics-teams)).
- **Autodesk Aurora**: Uses Slang for single-source cross-platform ray tracing across Direct3D, Vulkan, and Metal ([Khronos Press Release](https://www.khronos.org/news/press/khronos-group-launches-slang-initiative-hosting-open-source-compiler-contributed-by-nvidia)).
- **NVIDIA Omniverse / RTX Remix / Slang.D**: Uses Slang for production ray-tracing and differentiable Gaussian splatting rasterization ([4D Pipeline](https://blog.4dpipeline.com/entering-the-slang-ecosystem-a-newcomers-guide-for-graphics-teams)).

*(Note: Valve's "10 lines modified" metric is vendor/consortium-reported in the Khronos announcement; complex custom preprocessor macros or non-standard HLSL extensions can still require target-specific audits.)*

## 3. Design Trade-Offs, Failure Modes & ABI Pitfalls

1. **"Compiles Everywhere" != "Runs Identically Everywhere"**: Slang's capability system type-checks target feature availability at compile time, but API semantics still diverge across backends (e.g., SPIR-V `discard` post-1.6, WGSL's stricter pointer/atomic/write-only texture restrictions, Metal argument buffers vs. SPIR-V `ParameterBlock` and `DescriptorHandle<T>` layouts, and matrix storage conventions) ([Slang User Guide](http://shader-slang.org/slang/user-guide/get-started); [4D Pipeline](https://blog.4dpipeline.com/entering-the-slang-ecosystem-a-newcomers-guide-for-graphics-teams)).
2. **Legacy DLL / Shared Library Breakage (`-lslang` / `slang.dll`)**: Any Rust `build.rs`, Zig `build.zig`, or Nix derivation linking `-lslang` or loading `slang.dll` via `dlopen`/`LoadLibrary` will break once PR `#14733` lands in late 2026; consumers must migrate explicitly to `libslang-compiler` / `slang-compiler.dll` ([Issue `#9203`](https://github.com/shader-slang/slang/issues/9203)).
3. **Heavy C++ Compiler Footprint vs. Pure-Rust Toolchains**: Unlike `wgpu`/`naga` (pure Rust, zero C++ build dependency), embedding Slang at runtime pulls in a large C++ shared library (and LLVM 21 when the direct LLVM IR backend is enabled). For client apps (`id` on Android/Wasm), **offline AOT shader compilation** via `slangc` in Nix/CI into SPIR-V and WGSL is vastly leaner than shipping `libslang-compiler` inside mobile APKs or browser bundles.
4. **Rust Bindings Maturity**: Community Rust crates (e.g., `slang-rs`, which added reflection API support in June 2025) wrap Slang's C++/COM-style binary interface rather than enjoying first-party Khronos Rust maintenance, meaning reflection structs and FFI headers require version pinning against `libslang-compiler` ([Slang Discussion `#5214`](https://github.com/shader-slang/slang/discussions/5214)).

## 4. Comparison: Khronos Slang vs. WGSL/WESL, CubeCL & `rust-gpu`

Drawing on Dimforge's January 2026 cross-platform GPU computing evaluation for Rapier and our catalog's existing `CubeCL` and `wgpu`/Skia entries ([Dimforge — 2025 Review & 2026 Goals](https://dimforge.com/blog/2026/01/09/the-year-2025-in-dimforge/); [CrossTL — arXiv 2026](https://arxiv.org/html/2508.21256v2)):

| Dimension | Khronos Slang (`v2026.x`) | WGSL + WESL (`wgpu` / `naga`) | CubeCL (`0.11–0.12`) | `rust-gpu` (Community / VectorWare) |
| :--- | :--- | :--- | :--- | :--- |
| **Authoring Language** | HLSL-family with modules, generics, interfaces, autodiff | WebGPU Shading Language (+ WESL module extensions) | Rust proc-macro DSL (subset of Rust) | Standard `no_std` Rust compiled to SPIR-V |
| **Target Backends** | SPIR-V, WGSL, MSL, HLSL/DXIL, GLSL, CUDA/PTX, CPU/LLVM 21 | WebGPU natively; `naga` translates to SPIR-V, MSL, HLSL, GLSL | WGPU, CUDA, Metal, ROCm, CPU SIMD | SPIR-V (plus sibling `rust-cuda` for PTX) |
| **Compiler Footprint** | C++ (`slangc` CLI / `libslang-compiler` DLL/so + Wasm build) | Pure Rust (`naga` embedded in `wgpu`) | Pure Rust JIT + proc macros | Nightly `rustc` codegen backend |
| **Autodiff / CPU Testability** | First-class autodiff + direct CPU `.so`/`.dll` kernels w/ coverage | None built-in | Compute-focused JIT; no shader autodiff | Standard Rust unit tests on CPU (with `no_std` care) |
| **Best Fit for Our Stack** | AOT multi-API graphics/compute shader pipeline (`slangc` -> SPIR-V/WGSL) + CPU coverage tests | Zero-C++ runtime shader loading in Rust `wgpu` apps (`id`, Slint/Dioxus) | Rust-native GPU tensor/compute kernels without C++ | Sharing pure Rust physics/simulation structs directly with SPIR-V |

## 5. Cross-Platform, Wasm, Android & Relevance to `id`, `launchpad`, and Roc

- **Android Vulkan & 16 KB Page Size Alignment (`id`)**: Slang's strict Vulkan SPIR-V validation (`#9341`/`#8752`) and AOT `slangc` compilation let Android apps bundle pre-validated SPIR-V shaders (avoiding both runtime `libslang-compiler.so` APK bloat and on-device shader compilation jank), while keeping WGSL output synchronized for WebGPU/Wasm builds of the same UI or game runtime.
- **Roc / Zig / Rust FFI & DLL ABI Hygiene**: Slang's Q4 2026 removal of `slang.dll` / `libslang.so` proxy shims (`#9203`) is a textbook case study in DLL naming hygiene—reinforcing our repo's practice of pinning exact sonames/import libs and verifying cross-compiler ABI boundaries (`abi-cafe` / `abidiff`) rather than relying on legacy proxy DLLs.
- **Deterministic CPU Shader Testing in CI (`slangc v2026.13+`)**: Precompiling Slang shaders to callable native CPU `.so`/`.dll` kernels with coverage lets headless Linux/Nix CI runners test GPU shaders and compute kernels deterministically without requiring physical GPUs—highly relevant to ROC Arcade (`#28437`) and `launchpad` build pipelines.
- **WebAssembly Playground & Tooling**: Because the Slang compiler builds for WebAssembly, browser-based shader editors and docs sandboxes can compile and validate Slang -> WGSL entirely client-side alongside `wgpu` / WebGPU.

## 6. Related Catalog Entries

- [CubeCL 0.11–0.12 & CubeK (2025–2026): Rust Multi-Backend GPU Compute vs. faer & OpenBLAS](./cubecl-011-to-012-and-cubek-2025-2026-rust-2024-multi-backend-gpu-compute-jit-pliron-ir-wgpu-cuda-metal-cpu-simd-and-nix-tradeoffs-vs-faer-and-openblas-2026.md)
- [Google Skia Graphite & Rust Migration (2025–2026): Dawn WebGPU, Fontations & vs. Vello/Impeller](./google-skia-graphite-and-rust-migration-2025-2026-dawn-webgpu-backend-fontations-skrifa-android-18-rust-png-codec-graphics-cves-and-vs-vello-impeller-for-id-and-launchpad-2026.md)
- [Slint 1.16–1.18 (2026): Rust Declarative UI, `wgpu` 30, Vello Renderer & Android Insets](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
- [`abi-cafe` & `libabigail` `abidiff`: Cross-Compiler C ABI Verification for Rust, Zig & Roc DLL Boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [Android 17 ART, 16 KB Page Size & Rust JNI ABI (2026)](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md)

## 7. Sources

1. [Khronos Group — Launches Slang Initiative, Hosting Open Source Compiler Contributed by NVIDIA (Nov 2024)](https://www.khronos.org/news/press/khronos-group-launches-slang-initiative-hosting-open-source-compiler-contributed-by-nvidia)
2. [shader-slang/slang — Official GitHub Repository (Windows, Linux, macOS, WebAssembly)](https://github.com/shader-slang/slang)
3. [Slang User Guide — Target-Specific Functionalities (SPIR-V, Metal, WGSL, GLSL)](http://shader-slang.org/slang/user-guide/get-started)
4. [shader-slang/slang Issue `#9531` — Q4 2025 / Q1 2026 Release Highlights (LLVM 21.1.2 IR, `neural.slang`, Subgroup Intrinsics, Strict SPIR-V)](https://github.com/shader-slang/slang/issues/9531)
5. [shader-slang/slang Issue `#9203` — Remove `libslang` and `slang.dll` Proxy Shims (Q4 2026 / PR `#14733`)](https://github.com/shader-slang/slang/issues/9203)
6. [Context7 — Shader Slang (`slangc v2026.13+` CPU Kernel Precompilation & Coverage)](https://context7.com/shader-slang/slang)
7. [Mason Registry — `shader-slang/slang@v2026.23.1` & `slangd` LSP (Dec 2026)](https://mason-registry.dev/registry/list?search=harper-ls)
8. [shader-slang/slang Discussion `#5214` — `slang-rs` Rust Bindings & Reflection API (Jun 2025)](https://github.com/shader-slang/slang/discussions/5214)
9. [Dimforge — The Rapier Physics Engine 2025 Review & 2026 Goals (WGSL, Slang, CubeCL, `rust-gpu`, Jan 2026)](https://dimforge.com/blog/2026/01/09/the-year-2025-in-dimforge/)
10. [4D Pipeline — Entering the Slang Ecosystem (Dec 2025)](https://blog.4dpipeline.com/entering-the-slang-ecosystem-a-newcomers-guide-for-graphics-teams)
11. [CrossTL — Hub-Based Translation of GPU Programs (arXiv:2508.21256v2, Oct 2026)](https://arxiv.org/html/2508.21256v2)
