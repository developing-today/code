# Three.js `r171`–`r188` (2025–2026): `WebGPURenderer`, Three.js Shading Language (TSL), `RenderPipeline`, WebXR, Clustered Lighting & Comparison vs. Babylon.js, PlayCanvas, and `wgpu`

- **Domain / Lane**: Games & Engines (Lane 1)
- **Status**: Living research catalog entry (last verified December 26, 2026)
- **Related Tracking**: `Refs #20785`, `Refs #28437`
- **Primary Relevance to `developing-today/code`**: Evaluating the dominant MIT-licensed browser 3D/2.5D rendering library (`three/webgpu` + `three/tsl`) as a thin web/PWA presentation shell for ROC Arcade (`#28437`) 2.5D/3D cartridges, CRT/shader post-processing, and Launchpad interactive previews—contrasted against full engines (Babylon.js `v9.40`, PlayCanvas `v2.24`), 2D web runtimes (PixiJS `v8.19`, Phaser `v4.21`, LittleJS), and pure-Rust `wgpu`.

## Executive Summary

**Three.js** remains the largest browser 3D rendering ecosystem by a wide margin—**MIT-licensed**, ~150 KB core bundle, **122.6k GitHub stars**, and **41M weekly npm downloads** as of late November 2026 (with React Three Fiber accounting for ~20% of installs) ([State of Three.js 2026](https://threejsresources.com/state-of-threejs); [Cinevva Web Game Engines 2026](https://app.cinevva.com/blog/2026-06-09-web-game-engines-2026-comparison)). Unlike Babylon.js or PlayCanvas, Three.js is intentionally a **rendering library rather than a full game engine**: it provides a scene graph, cameras, lights, materials, loaders, and renderers, leaving physics, ECS, audio, and game-loop architecture to the host.

Between `r171` (November 2024) and **`r188` (December 21, 2026)**, Three.js underwent its most consequential architectural shift in a decade:

1. **Zero-Config `WebGPURenderer` with Automatic WebGL 2 Fallback**: Importing from `three/webgpu` uses WebGPU where available and automatically falls back to a WebGL 2 backend on unsupported browsers—critical because while global browser WebGPU support reached **86.83% full** (+3.32% partial) vs. **97.29% WebGL 2** (caniuse, Nov 27, 2026), roughly 1 in 8–10 visitors and many older Android GPU drivers still land on WebGL 2 ([State of Three.js 2026](https://threejsresources.com/state-of-threejs); [WebGPU vs WebGL 2026](https://dubralex.com/blog/webgpu-vs-webgl-2026)).
2. **Three.js Shading Language (TSL)**: A JavaScript/TypeScript node-graph shading language (`three/tsl`) that compiles once to both **WGSL** (WebGPU) and **GLSL** (WebGL 2). All new Three.js rendering features—clustered lighting (`r187`), `RenderPipeline` post-processing (`r183`), and custom compute—land in TSL first, while legacy raw GLSL `ShaderMaterial` code does **not** automatically translate to WebGPU ([State of Three.js 2026](https://threejsresources.com/state-of-threejs); [3D Product Configurators 2026](https://threejsresources.com/blog/3d-product-configurators-2026)).
3. **High API Churn Across `r181`–`r188` & Slower, Larger Releases**: Release spacing lengthened from a ~39-day average (`r177`–`r182`) to a **~63-day average** (`r183`–`r188`, 300–400 changelog entries per release), and every single release from `r181` through `r188` introduced breaking or migration-required changes across `WebGPURenderer`, node materials, or post-processing—making strict version pinning mandatory ([State of Three.js 2026](https://threejsresources.com/state-of-threejs)).

## Ecosystem Comparison: Browser 3D & WebGPU Hosts (2026)

| Dimension                   | Three.js (`r171`–`r188`)                                                    | Babylon.js (`v8`–`v9.40`)                                                  | PlayCanvas Engine (`v2.11`–`v2.24`)                            | `wgpu` + `naga` (Rust/Wasm)                                                 |
| --------------------------- | --------------------------------------------------------------------------- | -------------------------------------------------------------------------- | -------------------------------------------------------------- | --------------------------------------------------------------------------- |
| **Category**                | Minimal 3D rendering library                                                | Full batteries-included game engine                                        | Engine + hosted Unity-style editor                             | Low-level Rust WebGPU/Vulkan/Metal/DX12 API                                 |
| **License**                 | **MIT**                                                                     | **Apache 2.0**                                                             | **MIT** runtime; commercial hosted editor for private projects | MIT / Apache 2.0                                                            |
| **Core Footprint**          | ~150 KB core (highly tree-shakeable)                                        | Larger full engine; WGSL-native `v8.0` roughly halved WebGPU shader bundle | Lean mobile-tuned runtime                                      | Wasm binary + Rust runtime overhead                                         |
| **WebGPU + Fallback**       | `three/webgpu` auto-falls back to WebGL 2                                   | WebGPU + WebGL 2 (WGSL + GLSL dual core shaders)                           | WebGPU + WebGL 2                                               | WebGPU native + WebGL 2 fallback (with feature limits)                      |
| **Cross-Backend Shaders**   | **TSL** (JS/TS node graph → WGSL / GLSL)                                    | Dual native WGSL & GLSL + Node Material                                    | Engine shader chunks (WGSL/GLSL)                               | **WGSL** translated via `naga`                                              |
| **Built-In Game Systems**   | None (bring your own physics, ECS, audio, deterministic loop)               | Built-in Havok/Box3D physics, GUI, Inspector v2, XR                        | Component model, asset pipeline, SOG Gaussian splats           | None (pure GPU abstraction)                                                 |
| **Best Fit for ROC Arcade** | Thin MIT web/PWA presentation shell driven by a deterministic Roc/Wasm core | All-in-one TypeScript 3D web engine with built-in physics & inspector      | Studio/mobile-optimized 3D web games (if hosted editor fits)   | Single native+web Rust host shell with identical desktop & browser renderer |

Sources: [State of Three.js 2026](https://threejsresources.com/state-of-threejs), [Cinevva Three.js vs Babylon.js 2026](https://app.cinevva.com/guides/threejs-vs-babylonjs), [Cinevva Web Game Engines 2026](https://app.cinevva.com/blog/2026-06-09-web-game-engines-2026-comparison), [Babylon.js `v8`–`v9.40`](./babylonjs-v8-to-v940-2025-2026-webgpu-frame-graph-clustered-lighting-inspector-v2-cli-and-box3d-havok-wasm-vs-pixijs-3d-and-wgpu-for-roc-arcade-2026.md), [PlayCanvas `v2.11`–`v2.24`](./playcanvas-engine-v211-to-v224-2025-2026-webgpu-draw-call-speedups-sog-gaussian-splatting-supersplat-mit-runtime-vs-hosted-editor-and-babylonjs-threejs-for-roc-arcade-2026.md).

## `r181` → `r188` Changelog & Breaking Migration Map (2025–Dec 2026)

Unlike SemVer libraries, Three.js removes previously deprecated APIs on every minor `rNNN` release. Teams pinning `three` must track the following 2026 milestones ([State of Three.js 2026](https://threejsresources.com/state-of-threejs); [3D Product Configurators 2026](https://threejsresources.com/blog/3d-product-configurators-2026); [GitHub Releases `three-types/three-ts-types`](https://github.com/three-types/three-ts-types/releases)):

- **`r181`**: Deprecated `renderAsync()` and `computeAsync()` on `WebGPURenderer`; the renderer now initializes automatically inside the animation loop or explicitly via `await renderer.init()`.
- **`r183`**: Renamed `PostProcessing` to **`RenderPipeline`**; deprecated `Clock` in favor of **`Timer`**; reworked WebGPU shadows (legacy shadow bias values often need lowering to prevent peter-panning).
- **`r184`**: Introduced **`HTMLTexture`** built on the WICG HTML-in-Canvas API to draw live DOM elements into GPU textures (experimental—gate behind explicit browser feature detection).
- **`r185`**: Changed premultiplied alpha behavior in `WebGPURenderer` (compositing/blending regressions typically require setting an explicit opaque background color).
- **`r186` (September 2026)**: Removed `PCFSoftShadowMap` on `WebGPURenderer` (standard `PCFShadowMap` now produces soft shadows) and added a native **Gaussian splat** renderer ([Cinevva Web Game Engines 2026](https://app.cinevva.com/blog/2026-06-09-web-game-engines-2026-comparison)).
- **`r187` (October 30, 2026)**: Added **WebXR on `WebGPURenderer`** and **clustered lighting**; removed APIs deprecated in `r177`; switched custom light registration to `CustomLight.registerNode()`.
- **`r188` (December 21, 2026) & TypeScript 6 Typings**: Current release as of late December 2026. Companion `@types/three` (`three-ts-types`) removed its `@webgpu/types` dependency because WebGPU types now ship in **TypeScript 6** (TypeScript 5 projects must install and reference `@webgpu/types` manually, `#2100`), made `WebGPURenderer.compileAsync()` truly non-blocking (`#2068`), and added `forceWebGL` to `Inspector` (`#2073`) for deterministic fallback testing.

## Architecture, Trade-Offs & Failure Modes

### 1. Dual-Backend Discipline ("WebGPU with a Seatbelt")

While `caniuse` shows **86.83%** global WebGPU support (November 2026) across Chrome, Edge, Firefox, and Safari 26 (macOS/iOS/visionOS), an August 2026 telemetry study noted only **0.004%** of Chrome page loads actively submitting WebGPU work ([State of Three.js 2026](https://threejsresources.com/state-of-threejs); [3D Product Configurators 2026](https://threejsresources.com/blog/3d-product-configurators-2026)). Mobile GPU driver quirks—not browser flags—are now the main source of WebGPU regressions. Operational rules for production web hosts ([WebGPU vs WebGL 2026](https://dubralex.com/blog/webgpu-vs-webgl-2026)):

- **Always test both backends**: Use `Inspector` `forceWebGL` (`three-ts-types #2073`) and an older Android device in CI/manual sweeps so the WebGL 2 path never silently rots.
- **Author shaders in TSL, not raw GLSL**: Any custom CRT scanline, palette-quantization, or outline shader written in `ShaderMaterial` GLSL will fail on `WebGPURenderer` until ported to TSL.
- **Design for the WebGL 2 floor**: Treat WebGPU compute-shader effects as progressive enhancement unless you also maintain a WebGL 2 equivalent.

### 2. Performance & Frame-Pacing Signals (Caveat: Mixed Version Benchmarks)

- Third-party benchmarks (e.g., [VayuPress 2026](https://www.vayupress.com/benchmark-threejs-vs-babylonjs-vs-playcanvas-2026-webgl), note: tested older baseline versions `Three.js r168` / `Babylon.js 7.0` / `PlayCanvas 1.62` rather than late-2026 `r188` / `v9.40` / `v2.24`) highlight an enduring structural trade-off: Three.js excels on **minimal initial payload and static-mesh throughput** because it carries no built-in physics or editor runtime, whereas PlayCanvas prioritizes tight mobile GPU memory budgets and lower frame-time variance on ARM Mali GPUs, and Babylon.js leads on built-in skinned glTF animation and inspector/XR ergonomics. Treat exact FPS deltas from older-version benchmarks as directional only and re-measure on target `r188` `WebGPURenderer` scenes.

### 3. AI-Generated Code Drift & Deprecation Hygiene

Because Three.js deletes deprecated APIs every ~10 releases and `r181`–`r188` changed `Clock` → `Timer`, `PostProcessing` → `RenderPipeline`, and `renderAsync()` → `await renderer.init()`, LLM-generated Three.js snippets frequently emit removed calls ([State of Three.js 2026](https://threejsresources.com/state-of-threejs)). Enforce TypeScript strict checking (`@types/three` pinned to the exact `rNNN` release) and automated headless Playwright render smoke tests in CI.

## Concrete Relevance to ROC Arcade (`#28437`) & `developing-today/code`

1. **Thin Browser/PWA Presentation Shell for 2.5D/3D ROC Cartridges**: Because Three.js is MIT-licensed and imposes zero game-loop or ECS opinions, a deterministic Roc/Wasm simulation core can own fixed-timestep physics, input, and rollback state snapshots while feeding a compact command buffer (transforms, sprites, meshes, palette/CRT uniforms) into a pinned `three/webgpu` `r188` shell.
2. **Unified CRT & Post-Processing via TSL `RenderPipeline`**: Writing ROC Arcade's scanline, bloom, and integer-scale shaders once in **TSL** (`three/tsl`) compiles cleanly to both WGSL on desktop/modern mobile WebGPU and GLSL on older Android/WebGL 2 devices without maintaining two shader codebases.
3. **When to Choose Another Engine Instead**:
   - Choose **`wgpu` + `naga`** when a single Rust codebase must render identically on native Linux/Windows/macOS/Android cabinets _and_ WebAssembly ([`wgpu` & `naga`](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)).
   - Choose **PixiJS `v8.19`**, **Phaser `v4.21`**, or **LittleJS** for pure 2D browser cartridges where a 3D scene graph is unnecessary overhead ([PixiJS `v8.18`–`v8.19`](./pixijs-v8-18-to-819-and-pixijs-3d-nov-2026-webgpu-compute-culling-transient-msaa-html-source-and-agent-skills-vs-phaser-4-and-littlejs-for-roc-arcade-2026.md); [Phaser `v4.0`–`v4.21`](./phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md); [LittleJS](./littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md)).
   - Choose **Babylon.js `v9.40`** if a web-only 3D title needs built-in Havok/Box3D physics, Inspector v2, and frame-graph tooling out of the box ([Babylon.js `v8`–`v9.40`](./babylonjs-v8-to-v940-2025-2026-webgpu-frame-graph-clustered-lighting-inspector-v2-cli-and-box3d-havok-wasm-vs-pixijs-3d-and-wgpu-for-roc-arcade-2026.md)).

## Cross-References in This Research Catalog

- [Babylon.js `v8`–`v9.40`: WebGPU Frame Graph, Clustered Lighting, Inspector v2 & Box3D/Havok Wasm](./babylonjs-v8-to-v940-2025-2026-webgpu-frame-graph-clustered-lighting-inspector-v2-cli-and-box3d-havok-wasm-vs-pixijs-3d-and-wgpu-for-roc-arcade-2026.md) — full-engine Apache 2.0 WebGPU counterpart.
- [PlayCanvas Engine `v2.11`–`v2.24`: WebGPU Draw-Call Speedups, SOG Gaussian Splatting & Hosted Editor Trade-Offs](./playcanvas-engine-v211-to-v224-2025-2026-webgpu-draw-call-speedups-sog-gaussian-splatting-supersplat-mit-runtime-vs-hosted-editor-and-babylonjs-threejs-for-roc-arcade-2026.md) — mobile-tuned MIT runtime & Gaussian splatting peer.
- [PixiJS `v8.18`–`v8.19` & PixiJS 3D: WebGPU Compute Culling & Transient MSAA](./pixijs-v8-18-to-819-and-pixijs-3d-nov-2026-webgpu-compute-culling-transient-msaa-html-source-and-agent-skills-vs-phaser-4-and-littlejs-for-roc-arcade-2026.md) — 2D-first WebGPU alternative.
- [`wgpu` & `naga` (2025–2026): Pure-Rust WebGPU, Vulkan/Metal/DX12 & WGSL Translation](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md) — native + Wasm Rust GPU host alternative.
- [Phaser `v4.0`–`v4.21`: Beam WebGL RenderNodes & Unified Filters](./phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md) — 2D arcade web engine peer.
- [LittleJS (2025–2026): 29 KB Zero-Dependency HTML5 Engine](./littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md) — ultra-small single-file web cartridge reference.
- [Rive `2.5.8` vs. `dotlottie-rs` & `ThorVG`: Interactive Vector Runtimes](./rive-258-animascript-wasm-renderer-vs-dotlottie-rs-0161-and-thorvg-10-114-interactive-vector-runtimes-for-roc-arcade-and-launchpad-2026.md) — companion UI/HUD vector rendering layer for web shells.

## Sources

- [Three.js Resources — State of Three.js 2026 (r188, Dec 21, 2026)](https://threejsresources.com/state-of-threejs)
- [Three.js Resources — 3D Product Configurators in 2026: WebGPU Support & Usage Data](https://threejsresources.com/blog/3d-product-configurators-2026)
- [GitHub — `three-types/three-ts-types` Releases (`@types/three`, TS 6 WebGPU types, `compileAsync`, `forceWebGL`)](https://github.com/three-types/three-ts-types/releases)
- [Alex Dubranov — WebGPU vs WebGL in 2026: Fallback Patterns & TSL](https://dubralex.com/blog/webgpu-vs-webgl-2026)
- [Cinevva — Three.js vs Babylon.js (2026)](https://app.cinevva.com/guides/threejs-vs-babylonjs)
- [Cinevva — Web Game Engines in 2026: PlayCanvas vs Three.js vs Babylon.js](https://app.cinevva.com/blog/2026-06-09-web-game-engines-2026-comparison)
- [VayuPress — Benchmark: Three.js vs Babylon.js vs PlayCanvas (2026)](https://www.vayupress.com/benchmark-threejs-vs-babylonjs-vs-playcanvas-2026-webgl)
