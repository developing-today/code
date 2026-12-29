# Stride 4.3 to 4.4.4 & 4.5-beta (2025–2026): .NET 10, Native AOT, SPIR-S/SDSL Shader Compiler, Vulkan/D3D12 Rewrite, BepuPhysics v2 & Avalonia Editor vs. Godot 4.8 and MonoGame for ROC Arcade

- **Category:** Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Status:** Living Research Entry (verified December 2026)
- **Tracking:** `Refs #20785` (ROC Arcade Catalog `#28437`)
- **Latest Verified Releases:** Stride **4.3** (Nov 14, 2025), **4.4** (Oct 9, 2026), **4.4.4** (Dec 16, 2026), and **4.5.12-beta** (Dec 20, 2026)

## 1. Executive Summary

Between November 2025 and December 2026, **Stride** (the .NET Foundation's MIT-licensed C# 2D/3D game engine, formerly Silicon Studio's Paradox/Xenko) executed the largest modernization in its history across **4.3**, **4.4.x**, and the **4.5.12-beta** preview:

1. **Modern .NET 10, C# 14 & Native AOT:** Stride 4.3 aligned directly with **.NET 10** and **C# 14** (well ahead of Unity), and Stride 4.4 added **Native AOT & trimming support** (`<PublishAot>true</PublishAot>`), **single-file C# apps**, **`.slnx` default solutions**, and dropped 32-bit targets (64-bit only).
2. **SPIR-S / SPIR-V Shader Compiler & Explicit-Barrier Vulkan/D3D12 Rewrite:** Stride 4.4 replaced its legacy text-stitching SDSL pipeline with an end-to-end bytecode pipeline—compiling each `.sdsl` file once to **SPIR-S** (SPIR-Stride, an extended SPIR-V dialect) and composing `.sdfx` effects directly in bytecode—alongside a ground-up Vulkan and Direct3D 12 rewrite using explicit barriers/layouts (requiring D3D12 Enhanced Barriers) and exact-pass GPU hang diagnostics.
3. **Pure-C# BepuPhysics v2 & Cross-Platform Tooling:** Stride 4.3 brought **BepuPhysics v2** integration ahead of Bullet in features; Stride 4.4 promoted **Linux** out of experimental status, shipped **`stride.cli`** (`dotnet tool install -g stride.cli`) and 2x–10x faster cached asset builds, enabled running the WPF Game Studio on Linux via Proton, and paved the way for **Stride 4.5.12-beta**'s native **Avalonia Game Studio** on Linux and macOS.
4. **Hard Boundary for ROC Arcade:** Despite its strong MIT license, C#/.NET 10 ergonomics, and bytecode shader architecture, **Stride has zero official Web/WebAssembly target** ("focus remains on desktop and mobile"), still relies on **X11/XWayland** on Linux (no native Wayland fractional scaling), and requires `>= 5 GB` disk space—making it a **reference architecture** for shader-bytecode composition, compile-time typed asset handles, and IL build-time serialization rather than a primary cartridge runtime for ROC Arcade's Wasm-first goals.

## 2. History, Governance & Licensing

- **Lineage:** Originally created by Silicon Studio (Japan) as **Paradox** (Alpha 1.0 in Sep 2014), renamed **Xenko** (GPLv3 / commercial dual-license through Xenko 2.x), transitioned to pure **MIT License** for both engine and editor in August 2018 (Xenko 3.0) when Silicon Studio ended commercial backing, and renamed **Stride** in April 2020 upon joining the **.NET Foundation** ([Stride Wikipedia](<https://en.wikipedia.org/wiki/Stride_(game_engine)>), [Stride GitHub](https://github.com/stride3d/stride)).
- **Licensing & Contribution:** Both the runtime and Game Studio editor are **MIT-licensed** (with third-party notices for bundled libraries), permitting open- and closed-source commercial titles with zero royalties; upstream contributors sign a Contributor License Agreement (CLA) ([Stride FAQ](https://www.stride3d.net/faq/), [Stride GitHub](https://github.com/stride3d/stride)).
- **Release Cadence (2025–2026):**
  - **4.3** (Nov 14, 2025): .NET 10, C# 14, BepuPhysics v2, Vulkan compute shaders, Custom Assets, Interface Processor, OpenXR Passthrough & VR haptics, Assimp replacing C++/CLI FBX importer ([Announcing Stride 4.3](https://www.stride3d.net/blog/announcing-stride-4-3-in-dotnet-10/)).
  - **4.4** (Oct 9, 2026; patches through **4.4.4** on Dec 16, 2026): Vulkan/D3D12 rewrite, SPIR-S/SPIR-V SDSL compiler, Native AOT & trimming, `stride.cli`, compile-time typed `Assets.*` references, replacement assets, 2x–10x faster cached asset builds, 64-bit only, Linux graduated from experimental ([Announcing Stride 4.4](https://www.stride3d.net/blog/announcing-stride-4-4/), [Stride 4.4 Release Notes](https://github.com/stride3d/stride-docs/blob/master/en/release-notes/4.4.md/), [Stride Download](https://www.stride3d.net/download/)).
  - **4.5.12-beta** (Dec 20, 2026): Preview of the cross-platform **Avalonia** Game Studio running natively on macOS and Linux ([Stride Download](https://www.stride3d.net/download/)).

## 3. Core Architecture & 2025–2026 Technical Shifts

### 3.1 SPIR-S / SPIR-V SDSL Shader Pipeline & Explicit-Barrier Vulkan/D3D12

Historically, Stride's composable shader language (**SDSL** / `.sdsl` mixins + `.sdfx` effects) stitched shader source text together at permutation time, causing runtime/compile-time hangs and parser fragility. Stride 4.4 replaced this with a bytecode-first pipeline ([Stride 4.4 Release Notes](https://github.com/stride3d/stride-docs/blob/master/en/release-notes/4.4.md/)):

- **Parse once to SPIR-S:** Each `.sdsl` shader is parsed once into a **SPIR-S** (SPIR-Stride) extended SPIR-V module.
- **Bytecode mixin composition:** `.sdfx` effects mix and compose pre-compiled SPIR-S modules directly as bytecode—never re-parsing text—before emitting standard **SPIR-V** for GPU backends. This cuts permutation compile time and unlocks future ray tracing, mesh shaders/meshlets, and wave intrinsics.
- **Vulkan & Direct3D 12 overhaul:** Both low-level backends now enforce an **explicit barrier/layout model** (Direct3D 12 requires **Enhanced Barriers**), improving tessellation and compute shader reliability while adding GPU crash diagnostics that pinpoint the exact rendering pass responsible for a device hang.

### 3.2 .NET 10, Native AOT, `StrideAssemblyProcessor` & Typed Assets

- **Native AOT & trimming (4.4):** Enabling `<PublishAot>true</PublishAot>` in a platform `.csproj` compiles directly to native machine code without shipping a JIT runtime, reducing startup latency and supporting AOT-only targets like iOS—subject to standard .NET Native AOT constraints (no dynamic reflection in user code or third-party NuGet dependencies) ([Native AOT Manual](https://doc.stride3d.net/latest/en/manual/files-and-folders/building-the-game/native-aot.html)).
- **Build-time IL post-processing (`StrideAssemblyProcessor`):** During compilation, Stride's MSBuild SDK generates binary serializers for `[DataContract]` types, shader parameter keys, and auto module initializers, while `.ssdeps` manifests resolve and package native `.dll`/`.so`/`.dylib` dependencies cleanly across desktop, Android, and iOS ([Stride SDK Build Guide](https://doc.stride3d.net/en/contributors/engine/architecture/build/SDK-GUIDE.html)).
- **Compile-time typed assets & replacement assets (4.4):** Projects can load strongly typed `Assets.*` handles instead of stringly-typed `Content.Load<Model>("Models/Player")`, catching missing assets at compile time. External package asset URLs are now namespaced to prevent collisions, and **replacement assets** allow overriding assets from third-party packages or the engine itself without forking ([Announcing Stride 4.4](https://www.stride3d.net/blog/announcing-stride-4-4/)).
- **Asset-build cache & `stride.cli`:** A new asset-build cache speeds typical game asset builds by **2x** (and up to **10x** on Stride's internal test suite). The cross-platform CLI (`dotnet tool install -g stride.cli`) installs SDKs, scaffolds templates (`stride new topdownrpg`), and launches Game Studio across Windows, macOS, and Linux ([Stride 4.4 Release Notes](https://github.com/stride3d/stride-docs/blob/master/en/release-notes/4.4.md/), [Stride Download](https://www.stride3d.net/download/)).

### 3.3 Physics: Pure-C# BepuPhysics v2 vs. Legacy Bullet

- Stride 4.3 completed first-class integration of **BepuPhysics v2** (pure C#, SIMD-accelerated, multi-threaded). While Bullet remains the legacy default for existing projects, active maintainer effort is centered on Bepu, whose Stride integration is now ahead of Bullet in features and fixes longstanding Bullet character-controller quirks (slope sliding, moving platforms, constraint force scaling) ([Announcing Stride 4.3](https://www.stride3d.net/blog/announcing-stride-4-3-in-dotnet-10/), [Stride 4.4 Release Notes](https://github.com/stride3d/stride-docs/blob/master/en/release-notes/4.4.md/)).

## 4. Cross-Platform, Wasm, Android & Failure Modes

| Target / Dimension               | Stride 4.4.4 / 4.5-beta Status                                        | Key Caveats & Failure Modes                                                                                                                                                                                                     |
| :------------------------------- | :-------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Web / WebAssembly**            | **Unsupported**                                                       | Officially out of scope ("focus remains on desktop and mobile"); blocks browser-first arcade distribution ([Stride FAQ](https://www.stride3d.net/faq/)).                                                                        |
| **Linux (Runtime & Editor)**     | Runtime **full support** (4.4+); **Avalonia editor** in `4.5.12-beta` | Runtime uses **X11 / XWayland** only (no native Wayland fractional scaling); 4.4 WPF Game Studio requires Proton on Linux ([Linux Manual](https://doc.stride3d.net/latest/en/manual/platforms/linux/index.html)).               |
| **macOS**                        | Code-only builds in 4.4; **Avalonia editor** in `4.5.12-beta`         | Historically Windows-first; macOS marked with platform caveats in manual ([Platforms Manual](https://doc.stride3d.net/latest/en/manual/platforms/index.html)).                                                                  |
| **Android & iOS**                | Supported via `.NET MAUI` workload + Android NDK r25+                 | Per-platform `.csproj` split + `.ssdeps` native packaging; Native AOT requires auditing every NuGet dep for reflection ([Building from Source](https://doc.stride3d.net/en/contributors/engine/architecture/build/index.html)). |
| **Consoles**                     | **No official support**                                               | MIT source allows private forks, but no official console backends exist ([Stride FAQ](https://www.stride3d.net/faq/)).                                                                                                          |
| **Footprint & Build Complexity** | `>= 5 GB` install; multi-API MSBuild inner builds                     | Custom MSBuild SDK dispatches separate inner builds per `StrideGraphicsApi` (`Direct3D11`, `Direct3D12`, `Vulkan`); heavy compared to minimalist arcade hosts.                                                                  |

## 5. Comparison vs. Godot 4.8, MonoGame 3.8.5 / FNA, Bevy 0.20 & Fyrox 1.0

| Engine                      | License          | Language / Runtime             | Shader & GPU Pipeline                                         | Physics                          | Web / Wasm              | Linux / macOS Editor                   | Best Fit                                                     |
| :-------------------------- | :--------------- | :----------------------------- | :------------------------------------------------------------ | :------------------------------- | :---------------------- | :------------------------------------- | :----------------------------------------------------------- |
| **Stride 4.4.4 / 4.5-beta** | **MIT**          | C# 14 / .NET 10 (+ Native AOT) | SDSL -> **SPIR-S -> SPIR-V**; explicit-barrier Vulkan & D3D12 | **BepuPhysics v2** (C#) / Bullet | **No**                  | Proton (4.4) / **Avalonia** (4.5-beta) | C#/.NET 3D desktop/VR/mobile apps wanting MIT + Native AOT   |
| **Godot 4.8**               | MIT              | GDScript / C# / GDExtension    | Vulkan Mobile/Forward+, D3D12, Metal, GLES3                   | **Jolt Physics** / GodotPhysics  | **Yes** (Wasm SIMD)     | Native Linux/macOS/Android             | Full-featured cross-platform 2D/3D + Wasm + Android XR       |
| **MonoGame 3.8.5 / FNA**    | MS-PL / zlib     | C# / .NET (+ Native AOT)       | HLSL/MojoShader -> DX12/Vulkan/SDL_GPU                        | Bring-your-own (Bepu/Box2D)      | Community/KNI           | Code-first (no bundled editor)         | Lightweight 2D/indie C# preservation & custom arcade engines |
| **Bevy 0.20**               | MIT / Apache-2.0 | Rust                           | **wgpu / Naga** (WGSL -> Vulkan/Metal/DX12/WebGPU)            | Avian / Rapier                   | **Yes** (WebGPU/WebGL2) | Emerging / code-first                  | Pure-Rust ECS & WebGPU/native arcade hosts                   |
| **Fyrox 1.0**               | MIT              | Rust                           | OpenGL / WebGL2 (custom RG3D)                                 | Rapier                           | **Yes** (Wasm)          | Native Linux/macOS/Windows             | Editor-first Rust 3D games                                   |

## 6. Concrete Lessons & Relevance to `roc-arcade-program` & `developing-today/code`

1. **Adopt Stride's SPIR-S bytecode-composition insight (not the engine itself):** Stride 4.4's biggest architectural lesson is eliminating text-level shader permutation stitching by compiling shader modules once into an intermediate bytecode (`SPIR-S`) and composing variants directly in bytecode. For ROC Arcade host shells built on `wgpu`/`Naga` or `SDL_GPU`, pre-compiling shader modules/variants at cartridge build time avoids runtime stutter on Android and low-power cabinets.
2. **Compile-time typed asset handles & namespaced replacement assets:** Stride 4.4's `Assets.*` codegen and package-namespaced replacement assets map directly onto ROC Arcade cartridge bundles—catching broken sprite/audio paths at Roc compile time and letting themes or accessibility packs override base cartridge assets cleanly without mutating the core ROM.
3. **Why Stride is NOT a primary ROC Arcade runtime:** Lack of WebAssembly support, a `>= 5 GB` toolchain footprint, and X11-bound Linux presentation conflict with ROC Arcade's lightweight, Wasm-first, Wayland/Gamescope cabinet and browser cartridge targets. Keep **wgpu/Naga**, **SDL3 (`SDL_GPU`)**, **Godot 4.8**, and **Bevy 0.20** as primary host references, while tracking Stride 4.5's Avalonia editor rewrite as a benchmark for cross-platform .NET desktop tooling.

## 7. Related Catalog Entries

- [Godot 4.8 (Dec 2026): Docks, Embedded 2D Editing, Texture Streaming & Android SDK Refresh](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)
- [MonoGame 3.8.3–3.8.5 & FNA (2025–2026): NativeAOT, DX12/Vulkan Milestone & XNA Indie Preservation](./monogame-383-to-385-and-fna-2025-2026-nativeaot-dx12-vulkan-milestone-and-xna-indie-preservation-2026.md)
- [Bevy 0.16 to 0.20: ECS Relationships, GPU-Driven Rendering, Solari & Feature Collections](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
- [Fyrox 1.0 (March 2026): Editor-First Rust Game Engine, Scene Graph & Multiplatform CLI Export](./fyrox-10-march-2026-editor-first-rust-game-engine-scene-graph-hot-reloading-and-multiplatform-cli-export-2026.md)
- [OpenRA (2026 Playtests): .NET 10, ARM64, Fixed-Point Lockstep, MiniYAML Traits & GPLv3 Boundary](./openra-2026-playtests-dotnet10-arm64-fixed-point-lockstep-miniyaml-traits-replays-and-gplv3-boundary-for-roc-arcade-2026.md)
- [Jolt Physics v5.3 to v5.7 (2025–2026): C++17 Multicore Cross-Platform Determinism, Soft Bodies, Wasm & JoltC Bindings](./jolt-physics-v53-to-v57-2025-2026-cpp17-multicore-cross-platform-determinism-soft-bodies-wasm-and-joltc-zig-rust-bindings-vs-rapier-and-box3d-for-roc-arcade-2026.md)
- [wgpu and Naga (2025–2026): Pure-Rust WebGPU, Vulkan, Metal, DX12, MSRV 1.87 & WGSL/SPIR-V Translation](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)

## 8. Primary Sources

- [Announcing Stride 4.3 (.NET 10 & C# 14, Nov 14, 2025)](https://www.stride3d.net/blog/announcing-stride-4-3-in-dotnet-10/)
- [Announcing Stride 4.4 (Oct 9, 2026)](https://www.stride3d.net/blog/announcing-stride-4-4/)
- [Stride 4.4 Release Notes (`stride-docs`)](https://github.com/stride3d/stride-docs/blob/master/en/release-notes/4.4.md/)
- [Stride Download & 4.4.4 / 4.5.12-beta Status](https://www.stride3d.net/download/)
- [Stride Native AOT Manual](https://doc.stride3d.net/latest/en/manual/files-and-folders/building-the-game/native-aot.html)
- [Stride Linux Platform Manual](https://doc.stride3d.net/latest/en/manual/platforms/linux/index.html)
- [Stride Platforms Manual](https://doc.stride3d.net/latest/en/manual/platforms/index.html)
- [Stride SDK Build System Architecture Guide](https://doc.stride3d.net/en/contributors/engine/architecture/build/SDK-GUIDE.html)
- [Stride FAQ (Platforms, Web, Consoles & MIT License)](https://www.stride3d.net/faq/)
- [Stride GitHub Repository](https://github.com/stride3d/stride)
