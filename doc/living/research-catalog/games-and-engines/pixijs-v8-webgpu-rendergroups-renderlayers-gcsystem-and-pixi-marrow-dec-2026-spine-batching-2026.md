# PixiJS v8 (`8.23+`) & `pixi-marrow` (Dec 2026): WebGPU/WebGL2 `RenderGroups`, `RenderLayers`, `GCSystem` & Batched Spine 4.1–4.3 Runtimes

> **Status**: Living Research Reference (`Lane 1 — Games & Engines`)
> **Verified**: 2026-12-24
> **Primary Targets**: ROC Arcade Catalog (`#28437`), `store/`, `super/`, `player/` (browser 2D rendering shells, WebGPU/WebGL2/Canvas2D fallback chains, GPU memory hygiene, and machine-readable frame-budget diagnostics)
> **Related Catalog Entries**:
> - [Phaser v4.0 Caladan to v4.2.1 Giedi (2026): Beam WebGL RenderNodes, Unified Filters & Tauri Packaging vs. Excalibur & LittleJS](./phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md)
> - [Excalibur v1.0 (Nov 2026): TypeScript 2D Lighting, Multipass Shaders, Serialization & CLI Codemods](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md)
> - [KAPLAY v3001 to v4000-alpha28 (2025–2026): Kaboom Successor, Typed Scenes, Systems, IK & WebGL](./kaplay-v3001-to-v4000-alpha28-2025-2026-kaboom-successor-typed-scenes-systems-ik-and-webgl-2026.md)
> - [LittleJS (2025–2026): Zero-Dependency 2D/3D HTML5 Engine, 29 KB Tree-Shaken Bundles & Single-File Arcade](./littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md)
> - [`wgpu` & `naga` (2025–2026): Pure-Rust WebGPU, Vulkan/Metal/DX12, MSRV 1.87 & WGSL/SPIR-V Translation](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)

## Executive Summary

**PixiJS v8** (`pixi.js` `8.23+` as of late 2026) is the de facto high-throughput 2D browser rendering engine spanning **WebGL**, **WebGPU**, and **Canvas2D** behind an async initialization model (`await app.init(...)`) ([PixiJS Application guide](https://pixijs.com/8.x/guides/components/application)). Rather than shipping a monolithic game framework with physics and audio opinions (like Phaser or Excalibur), PixiJS v8 focuses tightly on GPU-resident 2D scene graphs: strict leaf-node separation (`Container` vs. `Sprite`/`Mesh`), GPU-side subtree transforms (`isRenderGroup: true`), decoupled draw-order **`RenderLayers`**, explicit static/dynamic GPU upload splits in **`ParticleContainer`**, texture-backed container snapshots (`cacheAsTexture`), and a timed GPU resource sweeper (**`GCSystem`**).

In December 2026, [`schmooky/pixi-marrow`](https://github.com/schmooky/pixi-marrow) (a clean-room Spine `4.1` / `4.2` / `4.3` runtime requiring `pixi.js 8.23+`) demonstrated how far PixiJS v8's `RenderGroup` and batching primitives can be pushed: batching 200 small skeletal rigs into a **single draw call**, cutting resting-skeleton GPU uploads to **0 KB/frame**, and shipping **26 machine-readable performance rules** (`pixi-marrow/perf-rules.json` + `npx pixi-marrow diagnose tree.json`) designed explicitly for both human engineers and coding agents.

## 1. PixiJS v8 Core Rendering & Memory Architecture

| Primitive | Mechanism & Semantics | Operational Trade-Off / Gotcha | Primary Source |
| :--- | :--- | :--- | :--- |
| **Async Multi-Backend `Application.init()`** | Supports WebGL, WebGPU, and Canvas2D. When no `preference` is set, PixiJS tries **WebGL → WebGPU → Canvas2D** in that order. | Canvas2D fallback strips filters, advanced blend modes, and shader-based effects. | [Application](https://pixijs.com/8.x/guides/components/application) |
| **Leaf-Node Scene Graph** | `Container` replaces legacy `DisplayObject`. Only `Container` holds children; `Sprite`, `AnimatedSprite`, `TilingSprite`, `MeshSimple`, `MeshPlane`, `MeshRope` are leaf nodes. | Enforces flatter traversal and cleaner batch boundaries compared to v7 arbitrary nesting. | [Scene Objects](https://pixijs.com/8.x/guides/components/scene-objects) |
| **`RenderLayer`** | Decouples draw order from logical parenting (`layer.attach(obj)`, `detach(obj)`, `zIndex`, `sortableChildren`). Objects retain logical parent transforms while rendering at the layer's slot. | Removing an object from its logical parent automatically detaches it from its `RenderLayer`; re-adding it to the parent requires **manual re-attachment** to the layer. | [Render Layers](https://pixijs.com/8.x/guides/concepts/render-layers) |
| **`RenderGroup` (`isRenderGroup: true`)** | Promotes a container subtree so translation/fade updates happen on the GPU rather than re-transforming and re-uploading child vertices on CPU. | Critical for moving/fading parents above batched geometry (codified as rules `MARROW001` and `MARROW002` in `pixi-marrow`). | [pixi-marrow](https://github.com/schmooky/pixi-marrow) |
| **`cacheAsTexture`** | Replaces v7 `cacheAsBitmap`; snapshots static subtrees into a single GPU texture refreshed via `updateCacheTexture()`. | **Silent failure** if container exceeds device max texture dimension (commonly `4096x4096`; PixiJS does not expose the limit, so apps must query `renderer.gpu.device.limits.maxTextureDimension2D` on WebGPU or `gl.getParameter(MAX_TEXTURE_SIZE)` on WebGL2). Cached items render at 100% scale ignoring transforms; filters must wrap the cached parent. | [Cache as Texture](https://pixijs.com/8.x/guides/components/scene-objects/container/cache-as-texture) |
| **`ParticleContainer`** | Strips children/events/filters and declares `dynamicProperties` (`position`, `rotation`, `vertex`, `color`) so only dynamic attributes upload per frame while static ones upload only on `update()`. | Experimental-but-stable API with a separate child-management API; inherits `alpha`, `tint`, and `blendMode` (`'inherit'` default) from ancestors. | [Particle Container](https://pixijs.com/8.x/guides/components/scene-objects/particle-container) |
| **`GCSystem` & Explicit `destroy()`** | JS GC cannot reclaim GPU textures, buffers, geometry, or WebGPU bind groups. `GCSystem` sweeps unused GPU resources every **30 s** (`gcFrequency: 30000`) after **60 s** unused (`gcMaxUnusedTime: 60000`). | Large simultaneous `destroy()` bursts cause single-frame hitches; PixiJS recommends staggering cleanup (e.g., 5 textures/frame), using `Assets.unload()`, and pooling frequent objects. | [Garbage Collection](https://pixijs.com/8.x/guides/concepts/garbage-collection) |

## 2. Case Study: `pixi-marrow` (Dec 18, 2026) Spine 4.1–4.3 Runtime on PixiJS `8.23+`

[`schmooky/pixi-marrow`](https://github.com/schmooky/pixi-marrow) illustrates modern PixiJS v8 performance engineering for 2D skeletal animation across WebGL2, WebGPU, WebGL1, and Canvas:

- **Unified Multi-Version Parity**: Loads Spine `4.1`, `4.2`, and `4.3` exports in a single package (even mixed in one scene) with a parity suite asserting bit-exact pose equality against each official `spine-core` version across IK, transform, path, physics, and slider constraints.
- **Automatic Draw-Call Batching**: Skeletons up to `1,024` vertices share draw calls automatically (**200 instances of a small rig render in 1 draw call**), including slots with additive color, provided no unrelated Pixi display object sits between them in draw order.
- **Author-Reported Benchmarks (Apple M4, 200 Instances; No Mobile Devices Tested)**:

| Metric (200 Instances, Apple M4) | `pixi-marrow` | Official `spine-pixi-v8` | Notes |
| :--- | :--- | :--- | :--- |
| **Full-frame CPU time (playing)** | `0.65 – 6.13 ms` | `1.24 – 19.4 ms` | `0.23x – 0.77x` CPU time (note: `pixi-marrow`'s `update()` alone is slower on 4 of 5 rigs because it places vertices during update). |
| **Full-frame CPU time (at rest)** | `0.03 – 0.09 ms` | `0.61 – 19.3 ms` | Ended animations run no timeline, place no vertices, and skip GPU uploads. |
| **Per-frame GPU upload (at rest)** | **`0 KB`** | `206 – 3,385 KB` | Zero per-frame vertex re-upload when parents use `isRenderGroup: true`. |

- **Agent-Friendly Diagnostics**: Ships `perf.report()`, debug overlays, and **26 stable-ID performance rules** (`#marrow001` for moving non-RenderGroup parents, `#marrow002` for fading non-RenderGroup parents) exported as JSON (`pixi-marrow/perf-rules.json`) with an offline CLI analyzer (`npx pixi-marrow diagnose tree.json`).

## 3. Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

1. **Adopt `RenderGroup` & `RenderLayer` Contracts in ROC Arcade Web/Native Renderers**: Separating logical scene hierarchy from draw-order layers (`RenderLayer` for HUD/health bars/overlays) and promoting moving/fading UI or parallax containers into GPU-transformed groups (`isRenderGroup`) prevents vertex re-upload churn in `super/` and browser players.
2. **Guard Static Texture Caches Against `MAX_TEXTURE_SIZE` Silent Failures**: Any `cacheAsTexture`-style static tilemap/UI caching in `player/` or `store/` must explicitly query backend max texture limits (`maxTextureDimension2D` on WebGPU / `MAX_TEXTURE_SIZE` on WebGL2) and tile or refuse oversized caches instead of failing silently.
3. **Stagger GPU Resource Destruction Across Frames**: PixiJS's `GCSystem` guidance (staggering `destroy()` at ~5 textures/frame and pooling hot objects) is directly applicable to `super/` cabinet transitions so switching between ROC Arcade cartridges never triggers a GPU-deallocation frame hitch on WebGL/WebGPU or mobile Android WebViews.
4. **Ship Machine-Readable Performance Lint Rules for Agents**: `pixi-marrow`'s `perf-rules.json` + offline `diagnose tree.json` pattern is an immediately reusable idea for `doc/roc-arcade-program/`—giving both developers and automated quality lanes stable rule IDs for draw-call batch breaks, oversized textures, and unnecessary per-frame buffer uploads.

## 4. Verification & Sources

- [PixiJS v8 Docs — Application & Multi-Backend Init (WebGL / WebGPU / Canvas2D)](https://pixijs.com/8.x/guides/components/application)
- [PixiJS v8 Docs — Scene Objects (`Container` vs. Leaf Renderables)](https://pixijs.com/8.x/guides/components/scene-objects)
- [PixiJS v8 Docs — Render Layers](https://pixijs.com/8.x/guides/concepts/render-layers)
- [PixiJS v8 Docs — Cache as Texture (`cacheAsTexture` & GPU Limits)](https://pixijs.com/8.x/guides/components/scene-objects/container/cache-as-texture)
- [PixiJS v8 Docs — Particle Container (`dynamicProperties`)](https://pixijs.com/8.x/guides/components/scene-objects/particle-container)
- [PixiJS v8 Docs — Managing Garbage Collection (`GCSystem`)](https://pixijs.com/8.x/guides/concepts/garbage-collection)
- [GitHub — `schmooky/pixi-marrow` (Dec 18, 2026 Spine 4.1–4.3 Runtime for PixiJS `8.23+`)](https://github.com/schmooky/pixi-marrow)
- [`pixi-marrow` FAQ](https://pixi-marrow.schmooky.dev/faq/)
