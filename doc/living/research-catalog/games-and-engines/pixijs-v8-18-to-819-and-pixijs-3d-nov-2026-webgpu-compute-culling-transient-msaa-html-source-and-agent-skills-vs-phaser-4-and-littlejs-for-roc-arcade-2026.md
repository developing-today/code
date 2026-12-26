# PixiJS `v8.18`–`v8.19` & PixiJS 3D Open Beta (Jun–Nov 2026): Unified 2D/3D `View3D` Stage, WebGPU Compute Culling, Transient MSAA, `html-source`, and Bundled Agent Skills vs. Phaser 4 & LittleJS for ROC Arcade (`#28437`)

- **Catalog lane**: Research Library Lane 1 — Games & Engines
- **Captured**: 2026-12-26
- **Upstream project**: [PixiJS](https://pixijs.com/blog/pixi-3d-open-beta) (MIT license; 500,000+ weekly npm downloads as of June 2026)
- **Tracked milestones**: PixiJS `v8.18.0` / `v8.19.0` (2026-06-12), PixiJS 3D Open Beta (2026-11-12), `AssetPack 1.0.0`, `pixijs/pixijs-skills`
- **Relevance to `developing-today/code`**: Direct browser-shell rendering benchmark and architectural reference for the ROC Arcade Catalog (`#28437`) web host alongside [Phaser v4.2.1](./phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md), [Excalibur v1.0](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md), [LittleJS](./littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md), and [Rust `wgpu` / Naga](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)

## Executive Summary

PixiJS (`v8.x`, MIT licensed) crossed **500,000 weekly npm downloads** in June 2026 ([PixiJS June 2026 update](https://pixijs.com/blog/june-2026)) and expanded from a 2D WebGPU/WebGL2 renderer into a unified 2D+3D engine with **PixiJS 3D Open Beta** on November 12, 2026 ([Introducing PixiJS 3D](https://pixijs.com/blog/pixi-3d-open-beta)).

Four concrete 2026 engineering patterns in PixiJS matter directly for the ROC Arcade browser host and `id` / `launchpad` interactive canvases:

1. **Unified 2D/3D stage via `View3D` (`2026-11-12`)**: A 3D scene is a regular PixiJS display object (`View3D`) that composes inside any 2D stage—allowing either a full-screen 3D game with a 2D HUD overlay or a 2D arcade shell with embedded 3D elements sharing one `Assets` loader and pointer-event pipeline ([Introducing PixiJS 3D](https://pixijs.com/blog/pixi-3d-open-beta)).
2. **WebGPU-first with adaptive Safari/iOS compute-culling fallback**: PixiJS 3D uses WebGPU **render bundles**, **indirect draws**, and **compute-shader culling** while shipping an equally optimized WebGL2 fallback (`await app.init({ preference: 'webgpu' })`) where each browser downloads only the backend it uses. Crucially, on Safari and iPhone/iPad, PixiJS runs culling on the CPU for typical scenes and promotes to compute shaders only once batch sizes cross a measured threshold ([Introducing PixiJS 3D](https://pixijs.com/blog/pixi-3d-open-beta)).
3. **Mobile GPU bandwidth savings via Transient MSAA (`v8.19.0`)**: Texture sources accept an opt-in `transient` flag on WebGPU so MSAA buffers are discarded at render-pass completion instead of being written back to tile/system memory—directly cutting mobile GPU bandwidth on Android and iOS browsers ([PixiJS June 2026 update](https://pixijs.com/blog/june-2026)).
4. **Package-bundled AI agent skills (`v8.19.0` & PixiJS 3D)**: Starting in `v8.19.0`, official PixiJS skills (`pixijs/pixijs-skills`, plus `pixijs-3d`) ship directly inside `node_modules/pixi.js/skills/` so coding agents automatically pick up idiomatic batching/API patterns without external installation ([PixiJS June 2026 update](https://pixijs.com/blog/june-2026); [3D 101](https://pixijs.com/blog/pixi-3d-101)).

**Bottom-line guidance for ROC Arcade (`#28437`)**: Keep the ROC Arcade game simulation strictly pure in Roc/Wasm rather than coupling game logic to PixiJS's JS scene graph. However, borrow three host-level design patterns from PixiJS `v8.19`/3D for the ROC Arcade browser shell: (a) lazy backend code-splitting so WebGL2 clients never download WebGPU shaders/plumbing, (b) transient MSAA render targets on mobile tile GPUs, and (c) shipping concise agent-skill docs directly alongside the ROC Arcade host package.

## 2026 Feature & Architecture Breakdown

| Release / Milestone | Date | Verified Capabilities & Breaking Notes |
| :--- | :--- | :--- |
| **PixiJS 3D Open Beta** | 2026-11-12 | Unified 2D/3D `View3D` display object; WebGPU render bundles, indirect draws, and compute-shader culling (adaptive CPU→compute threshold on Safari/iOS/iPadOS); WebGL2 fallback with per-backend bundle splitting; PBR, Phong, flat, toon, and custom multi-pass materials; render graph, HDR, tone mapping, post-processing, particles, and cascaded shadows; `pixijs-3d` agent skill ([Introducing PixiJS 3D](https://pixijs.com/blog/pixi-3d-open-beta)) |
| **PixiJS `v8.18.0` & `v8.19.0`** | 2026-06-12 | 500k weekly npm downloads; opt-in WebGPU `transient` MSAA attachments; experimental `pixi.js/html-source` subpath (Chrome HTML-in-Canvas flag) mirroring live interactive DOM elements to GPU textures; sprite alpha-channel masks (`setMask({ mask, channel: 'alpha' })`); Graphics → SVG export; bundled `node_modules/pixi.js/skills/`; behavior changes to `FillPattern.setTransform(matrix)` and parent-inherited `ParticleContainer` blend modes ([June 2026 Update](https://pixijs.com/blog/june-2026)) |
| **PixiJS `v8` Core Architecture** | 2024–2026 | Reworked high-throughput `ParticleContainer` ([v8 Migration Guide](https://pixijs.com/8.x/guides/migrations/v8)) and `AssetPack 1.0.0` asset pipeline ([3D 101](https://pixijs.com/blog/pixi-3d-101)) |

## Technical Trade-Offs & Failure Modes

- **Renderer-first, not a deterministic game engine**: Unlike [Phaser 4](./phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md) or [Excalibur v1.0](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md), PixiJS provides no built-in fixed-timestep physics, replay recorder, or deterministic rollback loop. That is actually an advantage when used strictly as a thin presentation host over a deterministic Roc/Wasm core, but a trap if game state drifts into PixiJS display-tree transforms.
- **Experimental `html-source` browser gate**: `pixi.js/html-source` depends on Chrome's experimental HTML-in-Canvas flag and throws a clear error when unavailable ([June 2026 Update](https://pixijs.com/blog/june-2026)). Do not rely on it for production ROC Arcade HUDs or `launchpad` UI until cross-browser standardization lands.
- **Silent visual regressions on minor upgrades (`v8.19.0`)**: Two behavior changes landed in `v8.19.0`—`FillPattern.setTransform(matrix)` now applies the passed matrix directly (no longer inverting/rescaling by texture size), and `ParticleContainer` inherits non-default parent `blendMode` values ([June 2026 Update](https://pixijs.com/blog/june-2026)). Pin exact minor versions and run golden-frame visual diffs before bumping.
- **Safari / mobile WebGPU compute-shader overhead**: PixiJS's empirical finding that CPU culling beats GPU compute culling on Safari/iOS/iPadOS for small-to-medium scene batches is a crucial warning for any WebGPU ROC Arcade renderer: do not unconditionally dispatch compute passes for 2D sprite counts that fit in a single CPU-sorted vertex buffer.

## Comparison: Web Arcade Renderers & Engines (Late 2026)

| Engine / Renderer | License | GPU Backend | 2D / 3D Scope | Bundle & Authoring Model | Best Fit for ROC Arcade (`#28437`) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **PixiJS `v8.19` + PixiJS 3D** | MIT | WebGPU-first + WebGL2 fallback (split bundles) | Unified 2D + `View3D` 3D | Renderer-first TS/JS + bundled `skills/` | High-craft 2D/2.5D browser presentation host or `launchpad` canvas shell |
| **[Phaser `v4.2.1`](./phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md)** | MIT | Beam WebGL (`RenderNodes`, unified filters) | 2D full game framework | Batteries-included scenes, Arcade Physics, Tauri packaging | Full JS/TS 2D browser arcade games without a custom Wasm core |
| **[LittleJS](./littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md)** | MIT | WebGL2 + Canvas2D | Lightweight 2D/3D | Zero-dep, ~29 KB tree-shaken single-file bundles | Ultra-small jam cartridges and instant-load web embeds |
| **[Excalibur `v1.0`](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md)** | BSD-2-Clause | WebGL2 multipass shaders | 2D TypeScript engine | Built-in serialization, 2D lighting, CLI codemods | TypeScript-first 2D games needing structured scene serialization |
| **Rust [`wgpu` / Naga](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)** | MIT / Apache-2.0 | Native Vulkan/Metal/DX12 + WebGPU/WebGL2 | Low-level 2D/3D | Single Rust codebase across desktop, Android, and Wasm | Canonical multi-platform ROC Arcade host binary |

## Concrete Lessons for ROC Arcade (`#28437`) & `launchpad`

1. **Adopt WebGPU transient MSAA attachments on mobile**: When the ROC Arcade `wgpu` or web host enables MSAA, mark multisample color/depth textures transient/discard-store so mobile tile GPUs skip main-memory writeback.
2. **Keep 2D sprite culling on CPU unless batch sizes justify compute**: Follow PixiJS 3D's Safari/iOS benchmark lesson—keep classic 2D arcade sprite sorting and frustum culling on the CPU in the host shell, reserving WebGPU compute shaders for large particle or 3D instanced workloads.
3. **Co-locate agent skills with the ROC Arcade SDK**: Mirror `node_modules/pixi.js/skills/` by shipping concise, version-pinned ROC Arcade cartridge-authoring skills right inside the repo/SDK package (building on [Headless CLI & MCP Agent Game Authoring](./headless-cli-and-mcp-agent-game-authoring-for-roc-arcade-starter.md)).
4. **Split WebGPU vs. WebGL2 host bundles**: If ROC Arcade maintains a lightweight TypeScript/Wasm web loader, dynamically import only the active GPU backend so WebGL2-only devices do not pay WebGPU bundle size overhead.

## Related Catalog Entries

- [Phaser v4.0–v4.2.1 Beam WebGL RenderNodes & Unified Filters](./phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md)
- [Excalibur v1.0 (Nov 2026) TypeScript 2D Lighting & Multipass Shaders](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md)
- [LittleJS 29 KB Tree-Shaken HTML5 Arcade Engine](./littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md)
- [KAPLAY v3001–v4000-alpha28 Typed Scenes & Systems](./kaplay-v3001-to-v4000-alpha28-2025-2026-kaboom-successor-typed-scenes-systems-ik-and-webgl-2026.md)
- [Rust `wgpu` & Naga (WebGPU, Vulkan, Metal, DX12)](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)
- [Defold 1.12 Wasm HTML5 Builds & WebGPU Backend](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)
- [Headless CLI and MCP Agent Game Authoring for ROC Arcade](./headless-cli-and-mcp-agent-game-authoring-for-roc-arcade-starter.md)

## References

- [Introducing PixiJS 3D (Nov 12, 2026)](https://pixijs.com/blog/pixi-3d-open-beta) — `View3D`, WebGPU render bundles, indirect draws, adaptive Safari/iOS compute culling, WebGL2 fallback, and MIT licensing
- [PixiJS Update — June 2026 (`v8.18.0` / `v8.19.0`)](https://pixijs.com/blog/june-2026) — 500k weekly downloads, transient MSAA attachments, `pixi.js/html-source`, alpha sprite masks, bundled `skills/`, and `v8.19` behavior changes
- [PixiJS 3D 101 (Nov 18, 2026)](https://pixijs.com/blog/pixi-3d-101) — `AssetPack 1.0.0`, `ParticleContainer`, and `pixijs-skills` installation
- [PixiJS v8 Migration Guide](https://pixijs.com/8.x/guides/migrations/v8) — Reworked v8 `ParticleContainer` architecture
