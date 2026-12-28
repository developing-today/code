# Flax Engine (1.11–1.13) & Open 3D Engine / O3DE (25.10–26.10): .NET 10, WebGPU Web Export, Atom Renderer, Shared Libraries & Licensing vs. Godot 4.8, Bevy 0.20, and Unity 6 (2025–2026)

- **Catalog Lane**: Research Library Lane 1 — Games & Engines (`games-and-engines`)
- **Series Slug**: `research-library-lane1-b137-v1`
- **Status**: Completed (`2026-12-28`)
- **Next Refresh**: `2027-04-01` (Flax `1.14` Q1 2027 UI/Input/Scripting milestone & `2.0` branch cut; O3DE `27.05` WebAssembly third-party package readiness and native Wayland Editor stabilization)
- **Tracking Refs**: `Refs #20785`, `Refs #28437`

## Executive Summary

Between October 2025 and November 2026, two mid-to-AAA C++ 3D game engines—**Flax Engine** (`1.11` → `1.12` → `1.13`) and the Linux Foundation's **Open 3D Engine (O3DE)** (`25.10.0` → `26.05.0` → `26.10.0`)—shipped structural releases that sharpen their contrast against Godot `4.8`, Bevy `0.20`, Fyrox `1.0`, and Unity `6.x`:

- **Flax Engine (`1.11`–`1.13`)** closed two historic platform gaps in 2026: **Flax 1.12** (May 18, 2026) shipped initial **Web support powered by WebGPU**, MSDF fonts, and box-projected environment probes; **Flax 1.13** (October 21, 2026) migrated its base scripting runtime to **`.NET 10` LTS / `C# 14`** (including Nintendo Switch `.NET 10`), added half-resolution DDGI with bilateral upscaling, and published a formal **Flax 2.0 roadmap** (`1.14` Q1 2027, `1.15` Q3 2027, `2.0` late 2027). Its source-available **Flax EULA** charges **4% gross revenue above $250,000 per calendar quarter** per product—dramatically friendlier than legacy per-seat traps, yet **not OSI open source** and incompatible with pure MIT/Apache-2.0 distribution requirements.
- **O3DE (`25.10.0`–`26.10.0`)** remains **dual-licensed Apache-2.0 or MIT** with zero royalties and executed a major engineering cleanup: **25.10.0** (October 21, 2025) upgraded the codebase to **C++20**, migrated Automated Review CI from Jenkins to GitHub Actions with `CCache`/`SCCache`, and converted `AzCore`, `AzFramework`, and `AzToolsFramework` into **shared libraries (DLLs)**—slashing non-monolithic binary sizes by **54.50% on Windows** and **72.31% on Linux**, installer sizes by **26%/40%**, and editor RAM by up to **50%**. **26.10.0** (November 20, 2026) removed PhysX 4 in favor of PhysX 5 (with per-scene enhanced determinism), moved the **AZSL shader compiler** in-tree as a host tool, added **GTAO** and **DetourCrowd**, introduced experimental **Apple Silicon** and **Linux Wayland game launcher** support, and landed initial **Emscripten/WebAssembly build configuration groundwork** (not yet shippable pending third-party packages).
- **Verdict for `developing-today/code` & ROC Arcade (`#28437`)**: Neither engine is an appropriate host runtime for lightweight ROC Arcade cartridges—Flax is source-available EULA (4% royalty + mandatory credit/notification) with a `.NET 10`/C++ core, while O3DE requires a quad-core CPU + 16 GB RAM editor floor, ~2 GB RAM per build thread from source, and still lacks shippable WebAssembly or console SDKs. Both, however, offer concrete architectural patterns worth harvesting: Flax's **time-sliced async scene loading (default 30% frame budget)** and **Tracy CPU↔GPU correlation**, and O3DE's **shared-library core modularization**, **in-tree host shader compiler**, and **Apache-2.0/MIT Gem boundary**.

---

## 1. Architecture, History & 2025–2026 Evolution

### 1.1 Flax Engine (`1.11` → `1.12` → `1.13` → `2.0` Roadmap)

Created by Wojciech Figat (copyright 2012–present) as a lightweight, source-available C++ core paired with first-class C# scripting and a unified Visject node-graph editor (Materials, Particles, Behavior Trees, Visual Scripts, Animation Graphs), Flax targets Unity-to-Unreal crossover teams that want fast C++ iteration without Unreal's compile-time weight.

- **Flax 1.11 (October 29, 2025 — 929 commits, 129 PRs)** ([Flax 1.11 release post](https://flaxengine.com/blog/flax-1-11-released/)):
  - **Custom Shading Models** without modifying engine C++ source, plus **Decal Layers** with post-process masking.
  - **Time-Sliced Async Scene Loading**: Refactored level streaming to operate inside a configurable per-frame time budget (default **30% of frame time**, e.g., `4.8 ms` at 60 fps) to eliminate streaming hitches.
  - **Profiler & Threading Overhaul**: Added a grouped Memory Profiler (`ProfilerMemory.Dump`), **Tracy GPU profiling** with automatic timer queries and CPU-to-GPU event correlation, parallel GPU particle sorting with a fast path for emitters under `2,048` particles, and threading improvements that raised minimum FPS in the 10,000 falling-boxes stress sample from **47 fps to 75 fps** (vendor-reported benchmark).
- **Flax 1.12 (May 18, 2026 — 1,481 commits, 111 PRs)** ([Flax 1.12 release post](https://flaxengine.com/blog/flax-1-12-released/)):
  - **Initial Web Support via WebGPU**: Ships browser game export using WebGPU for rendering rather than legacy WebGL1/2 fallbacks.
  - **MSDF Fonts**: Multi-channel Signed Distance Field font rasterization for sharp scaled text, outlines, glow, and procedural texturing.
  - **Editor & Diagnostics**: Box Projection on Environment Probes for parallax-correct interior reflections, compact Content Window tree view, Direction Gizmo, Visject Wrangler lazy-connect/slot-in node editing, 4-frame averaged A/B performance measurement, and `GPUDevice.DumpResources` for GPU memory auditing.
  - **Vendor Rendering Benchmark**: Flax reported its Graphics Feature Tour running at **~150 fps in native 4K (`3840x2160`) without upscaling on an RTX 2080 Ti**, with ~10% gains on Flax Tech Demo 2022.
- **Flax 1.13 (October 21, 2026)** ([Flax 1.13 release post](https://flaxengine.com/blog/flax-1-13-released/)):
  - **`.NET 10` LTS & `C# 14` Migration**: Upgraded the base runtime from `.NET 8` (approaching EOL) to `.NET 10` LTS across desktop, mobile, and consoles (verified running `.NET 10` on Nintendo Switch).
  - **DDGI & Scripting**: Added half-resolution DDGI indirect lighting with bilateral upscaling, serialized `Interface<T>` object references across C++ and C# with editor object-picker support, and an `IOnlinePlatform` sample covering Steam and Xbox Live (with PS4/PS5/Switch behind registered developer NDAs).
  - **Flax 2.0 Roadmap**: `1.14` targeted for **Q1 2027** (new Editor style, UI/Input/Scripting focus, `2.0` branch cut), `1.15` in **Q3 2027** (bug fixes), and **Flax 2.0** in **late 2027**.

### 1.2 Open 3D Engine / O3DE (`25.10.0` → `26.05.0` → `26.10.0`)

Evolved from Amazon Lumberyard and hosted by the **Open 3D Foundation (Linux Foundation)** since 2021, O3DE is a modular C++20 3D engine where every subsystem—rendering (**Atom**), physics (**PhysX 5**), networking, terrain, animation, and **ROS 2 robotics simulation**—is packaged as a **Gem**.

- **O3DE 25.10.0 (October 21, 2025) & 25.10.1** ([O3DE 25.10.0 release notes](https://docs.o3de.org/docs/release-notes/archive/2510-0-release-notes/), [O3DE 25.10.1 release notes](https://docs.o3de.org/docs/release-notes/archive/2510-1-release-notes/), [O3DE 25.10 announcement](https://o3de.org/o3de-release-25-10-now-available/)):
  - **Shared Library Modularization**: Converted `AzCore`, `AzFramework`, and `AzToolsFramework` from static libraries linked into every Gem/tool into shared libraries (DLLs) for non-monolithic builds, eliminating `O3DEKernel` and duplicate PDB/DWARF debug symbols. Measured impact: **54.50% smaller built binaries on Windows**, **72.31% smaller on Linux**, **26% / 40% smaller installers**, and up to **50% lower editor RAM usage** with iteration times reduced from minutes to seconds.
  - **C++20 & CI Modernization**: Upgraded the engine codebase to **C++20** (`o3de#19125`), raised minimum CMake to `3.24`, added `CCache`/`SCCache` support for MSVC (`o3de#18767`), and migrated Automated Review CI from Jenkins to **GitHub Actions** (`o3de#18605`).
  - **25.10.1 Maintenance**: Removed mandatory Git requirement from Windows/Linux SDK installers, updated Android tooling to **Android Gradle Plugin 8.13**, added **Visual Studio 2026** support, and expanded **ROS 2** optional handlers (`o3de-extras#1007`).
- **O3DE 26.05.0 (May 27, 2026) & 26.10.0 (November 20, 2026)** ([O3DE 26.10.0 release notes](https://www.docs.o3de.org/docs/release-notes/2610-0-release-notes/), [O3DE release notes archive](https://www.docs.o3de.org/docs/release-notes/archive/)):
  - **Physics & Robotics Alignment**: Completed removal of **PhysX 4** (deprecated in `26.05`), aliasing legacy references to **PhysX 5** and adding an opt-in per-scene **enhanced determinism** mode. Added **DetourCrowd** collision avoidance to Recast Navigation and fixed `ArticulationLink` inertia-tensor computation from mass/shape to resolve joint-chain discrepancies with **NVIDIA Isaac Sim**.
  - **Atom Renderer & In-Tree AZSL**: Added **Ground Truth Ambient Occlusion (GTAO)** as an SSAO alternative, extended unlit materials (cutout/blended opacity, double-sided, billboard), and moved the **AZSL shader compiler** into the engine source tree as a host tool so every target compiles with an identical compiler.
  - **Core Cleanup**: Replaced legacy SFINAE in `AZStd` with **C++20 concepts** (`o3de#19890`), aliased `AZStd::move/array/span/pair` to `std::`, and removed the legacy CryEngine Sandbox plugin system in favor of Gems.
  - **Platform Milestones**: Added **experimental Apple Silicon (Mac ARM64)** builds without requiring Apple Clang, **Linux Wayland support for the Game Launcher** (switchable X11/Wayland), and **Emscripten configuration groundwork** for a future WebAssembly target.

---

## 2. Comparative Matrix: Flax 1.13 vs. O3DE 26.10 vs. Godot 4.8, Bevy 0.20 & Unity 6

| Dimension                      | Flax Engine `1.13` (Oct 2026)                                                                                                 | O3DE `26.10.0` (Nov 2026)                                                     | Godot `4.8` (Dec 2026)                  | Bevy `0.20` (2026)                    | Unity `6.x` (2026)                        |
| :----------------------------- | :---------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------- | :-------------------------------------- | :------------------------------------ | :---------------------------------------- |
| **License & Commercial Model** | Source-available **Flax EULA**; free <\$250K/qtr, **4% royalty >\$250K/qtr** ([Licensing](https://flaxengine.com/licensing/)) | **Apache-2.0 or MIT** (OSI open source, \$0 royalty)                          | **MIT** (\$0 royalty)                   | **MIT or Apache-2.0** (\$0 royalty)   | Proprietary seat tiers (post-Runtime-Fee) |
| **Primary Languages**          | C++ core + **`.NET 10` / `C# 14`** + Visject                                                                                  | **C++20** + Lua + ScriptCanvas                                                | C++ core + GDScript + C# (`.NET`)       | **Rust** (ECS-native)                 | C++ core + C# (CoreCLR `.NET 10`)         |
| **Graphics Backends**          | DX11, DX12, Vulkan, **WebGPU** (Web in `1.12`)                                                                                | **Atom** (DX12, Vulkan, Metal; SM 6.3 RT)                                     | Vulkan, DX12, Metal, GLES3              | `wgpu` (Vulkan, DX12, Metal, WebGPU)  | DX12, Vulkan, Metal, WebGPU GA            |
| **Web / Wasm Status**          | **Initial WebGPU Web export** (`1.12`, May 2026)                                                                              | **Not shippable** (Emscripten config groundwork only in `26.10`)              | Wasm + SIMD (WebGL2; WebGPU evolving)   | First-class Wasm + WebGPU             | Production WebGPU + Wasm Memory64         |
| **Android / Mobile**           | Supported (Vulkan + `.NET 10`)                                                                                                | Supported (Vulkan, AGP `8.13`); iOS experimental                              | Production (Vulkan Mobile, 16 KB pages) | Supported (Android via `wgpu`/Cargo)  | Production (16 KB pages, wide OEM)        |
| **Console Support**            | Switch (`.NET 10`), PS4/PS5, Xbox (NDA)                                                                                       | None listed officially                                                        | Third-party porters (NDA)               | None official                         | First-party NDA SDKs                      |
| **Hardware / Build Weight**    | Light–medium; fast C++/C# iteration                                                                                           | **Heavy** (Editor: quad-core + 16 GB RAM min; source: ~2 GB/thread)           | Very light (~100 MB binary)             | Medium (Rust compile times; hotpatch) | Heavy editor, fast prebuilt runtime       |
| **Best-Fit Niche**             | Small–mid C#/C++ 3D teams wanting Unity ergonomics + source access                                                            | Robotics/simulation (**ROS 2**), industrial digital twins, permissive AAA R&D | Indie 2D/3D, tools, rapid prototyping   | Code-first Rust games & custom hosts  | Commercial cross-platform 3D/mobile       |

---

## 3. Design Trade-Offs, Failure Modes & Known Caveats

### 3.1 Flax Engine Caveats

1. **Not OSI Open Source (EULA Governance Risk)**: Although full C++ and C# source lives on GitHub, contributions and usage are bound by the **Flax EULA** ([FAQ](https://flaxengine.com/faq/)). Commercial games must submit a pre-release notification form, display a mandatory Wojciech Figat copyright credit line, and file quarterly royalty reports once a product exceeds **\$250,000 gross revenue per quarter** ([Release checklist](https://flaxengine.com/release/)). Non-game SaaS or embedded tools require negotiating a custom per-seat or flat-fee license.
2. **Bus-Factor & Ecosystem Size**: Compared to Godot or Unity, Flax has a smaller third-party asset ecosystem and tighter core-maintainer concentration, and its **Flax 2.0** branch cut in Q1 2027 introduces expected breaking-change churn ahead of late-2027 `2.0`.
3. **Early WebGPU Export**: Web support landed in `1.12` (May 2026) as initial WebGPU-only support; browsers or older mobile GPUs lacking WebGPU do not have a WebGL2 fallback, and payload sizes include the `.NET` runtime overhead.

### 3.2 O3DE Caveats

1. **Heavyweight Build & Toolchain Footprint**: Building O3DE from source requires Git LFS, CMake `3.24+`, C++20 toolchains, and roughly **2 GB RAM per build thread** (with a quad-core + 16 GB RAM minimum just to run the Editor) ([O3DE 2026 profile](https://faun.dev/toolbox/o3de-vs-oak/)). Even after `25.10`'s 54.5%–72.3% binary size reductions, it remains far heavier than Godot, Bevy, or Fyrox for Nix/CI packaging.
2. **Active `26.10.0` Platform Bugs**: Official `26.10.0` release notes document three notable failure modes:
   - **Linux Editor native Wayland crash** (`o3de#19835` on both NVIDIA and AMD; Editor must run under X11/XWayland while the Game Launcher supports native Wayland).
   - **DX12 shutdown crash** from double-releasing a descriptor heap (`o3de#20141`, fixed on `development`).
   - **Vulkan terrain flicker** caused by bindless texture indexing (`o3de#20161`, fix in review).
3. **No Shippable WebAssembly or Console Targets**: `26.10.0` only laid Emscripten configuration groundwork—configuring still halts on third-party packages—and macOS/iOS remain experimental with no official console platform integrations.

---

## 4. Cross-Platform, Wasm, Android & Nix Implications

- **WebAssembly / Browser Delivery**: Flax `1.12+` is now viable for desktop WebGPU browser demos, but still heavier than purpose-built Wasm engines (`Defold`, `Bevy`, `SDL3`/`wgpu`) because it carries a full 3D deferred/PBR pipeline and `.NET` runtime. O3DE has **zero** production Wasm delivery path in 2026.
- **Android Packaging**: Both engines ship Vulkan on Android—Flax via `.NET 10` + pre-cooked Vulkan shaders (avoiding runtime shader compilation hitches, though Android 16 KB page alignment requires verifying native physics/plugin `.so` outputs), and O3DE via AGP `8.13` and GitHub Actions Linux-hosted Android build nodes. Neither approaches Godot `4.8`'s turnkey Android export ergonomics.
- **Nix & Reproducible Builds**: O3DE's migration of the **AZSL shader compiler** into the engine source tree (`26.10.0`) and removal of mandatory Git during SDK installation (`25.10.1`) simplify hermetic builds, yet its multi-gigabyte third-party package fetch and CMake/Python/Qt Editor stack remain expensive to package in Nix. Flax's custom `Flax.Build` C# build tool and EULA restrict redistributable Nix binary caching.

---

## 5. Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

1. **Do Not Adopt Either Engine as the ROC Arcade Host**:
   - **Flax** violates ROC Arcade's permissive MIT/Apache-2.0 open-source goal (source-available EULA + release notification + royalty threshold) and pulls `.NET 10` into a Roc/Rust/Zig host boundary.
   - **O3DE** is permissively licensed (Apache-2.0/MIT) and strong for **ROS 2 robotics / Isaac Sim digital-twin** work if Fleet ever needs 3D physics simulation, but its 16 GB RAM editor floor, missing Wasm target, and C++20/Qt build graph are a mismatch for sub-10 MB arcade cartridges.
2. **High-Value Architectural Patterns to Reuse**:
   - **Time-Sliced Asset & Scene Budgets (from Flax `1.11`)**: Adopt a configurable per-frame loading budget (e.g., `<= 30%` of frame time, `~4.8 ms` at 60 fps) in the ROC Arcade host loader so cartridge/asset streaming never drops frames on Android or WebGPU.
   - **Tracy CPU↔GPU Correlation & `DumpResources` (from Flax `1.11`–`1.12`)**: Wire Tracy GPU timer zones and a single-command GPU resource-memory dump into our `wgpu`/SDL3 arcade host harness to catch VRAM leaks and frame-pacing spikes early.
   - **In-Tree Host Shader Compiler & Shared-Core Modularity (from O3DE `25.10`–`26.10`)**: Keep our shader/asset compiler hermetic and built from the same workspace revision as the runtime (mirroring O3DE's in-tree AZSL move), and split dev-mode host plugins cleanly to avoid static-link debug-symbol bloat on Linux.
3. **Distinguishing Verified Facts vs. Vendor Claims vs. Speculation**:
   - _Verified facts_: Release dates, commit/PR counts, `.NET 10` migration, WebGPU web support (`1.12`), Flax 4% > \$250K/qtr EULA terms, O3DE `25.10` shared-library binary reductions (54.50%/72.31%), C++20 upgrade, PhysX 4 removal, GTAO, in-tree AZSL, and `26.10` known issues (`o3de#19835`, `o3de#20141`, `o3de#20161`).
   - _Vendor claims_: Flax's 47 → 75 fps falling-boxes scaling, ~150 fps 4K RTX 2080 Ti Feature Tour benchmark, and O3DE's "up to 50% editor RAM reduction" / "minutes to seconds" iteration improvement (all originate from official release posts rather than independent third-party benchmark suites).
   - _Forward-looking roadmap items_: Flax `1.14` (Q1 2027) / `2.0` (late 2027) schedule and O3DE completing third-party Emscripten packages for shippable WebAssembly.

---

## 6. Cross-Linked Catalog & Primary Sources

### Related Catalog Entries

- [Godot 4.8 (Dec 2026) — Docks, Embedded 2D Edit, Texture Streaming & Android SDK Refresh](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)
- [Bevy 0.16–0.20 — ECS Relationships, GPU-Driven Rendering, Solari & Feature Collections](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
- [Fyrox 1.0 (March 2026) — Editor-First Rust Game Engine, Scene Graph & CLI Export](./fyrox-10-march-2026-editor-first-rust-game-engine-scene-graph-hot-reloading-and-multiplatform-cli-export-2026.md)
- [Jolt Physics v5.3–v5.7 — Cross-Platform Determinism, Wasm & JoltC vs. Rapier/Box3D](./jolt-physics-v53-to-v57-2025-2026-cpp17-multicore-cross-platform-determinism-soft-bodies-wasm-and-joltc-zig-rust-bindings-vs-rapier-and-box3d-for-roc-arcade-2026.md)
- [MonoGame 3.8.3–3.8.5 & FNA — NativeAOT, DX12/Vulkan & XNA Preservation](./monogame-383-to-385-and-fna-2025-2026-nativeaot-dx12-vulkan-milestone-and-xna-indie-preservation-2026.md)
- [Defold 1.12 — 1.06 MB Wasm HTML5 Builds, WebGPU Backend & Engine Throttling](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)

### Primary References

- Flax Engine 1.11 Release Notes (Oct 29, 2025): https://flaxengine.com/blog/flax-1-11-released/
- Flax Engine 1.12 Release Notes — WebGPU Web Support & MSDF Fonts (May 18, 2026): https://flaxengine.com/blog/flax-1-12-released/
- Flax Engine 1.13 Release Notes — .NET 10 / C# 14 & Flax 2.0 Roadmap (Oct 21, 2026): https://flaxengine.com/blog/flax-1-13-released/
- Flax Engine Licensing, FAQ & Release Checklist: https://flaxengine.com/licensing/ | https://flaxengine.com/faq/ | https://flaxengine.com/release/
- O3DE 25.10.0 Release Notes (Oct 21, 2025): https://docs.o3de.org/docs/release-notes/archive/2510-0-release-notes/
- O3DE 25.10.1 Maintenance Release Notes: https://docs.o3de.org/docs/release-notes/archive/2510-1-release-notes/
- O3DE 26.10.0 Release Notes (Nov 20, 2026): https://www.docs.o3de.org/docs/release-notes/2610-0-release-notes/
- O3DE Release Notes Archive (`26.05.0`, `25.10.x`): https://www.docs.o3de.org/docs/release-notes/archive/
- O3DE 2026 Engine Profile & Hardware Requirements: https://faun.dev/toolbox/o3de-vs-oak/
