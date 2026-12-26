# PlayCanvas Engine `v2.11`–`v2.24.0` (2025–2026): WebGPU Draw-Call Speedups, SOG Gaussian Splatting & SuperSplat, MIT Runtime vs. Hosted Editor, and Comparison with Babylon.js & Three.js for ROC Arcade

- **Catalog lane**: Games & Engines (Research Library Lane 1)
- **Last verified**: 2026-12-26
- **Status**: Active living reference (`v2.11.0` Sep 2025 → `v2.20.0` Jun 2026 → `v2.23.0` Oct 2026 → `v2.24.0` Nov 2026)
- **Related issues**: `Refs #20785`, `Refs #28437`
- **Primary targets**: `doc/roc-arcade-program/`, ROC Arcade Catalog (`#28437`), `pkgs/id` web/WebGPU 3D & Gaussian splat viewer evaluation

## 1. Executive Summary

**PlayCanvas Engine `v2`** (`playcanvas/engine`, **MIT license**) is a browser-native WebGPU and WebGL2 3D game engine that evolved rapidly between September 2025 (`v2.11.0`) and November 2026 (`v2.24.0`, commit `0d07e10`) ([GitHub Releases `playcanvas/engine`](https://github.com/playcanvas/engine/releases); [PlayCanvas Forum `v2.24.0`](https://forum.playcanvas.com/t/engine-v2-24-0/42778)). Across this cycle, PlayCanvas differentiated itself from Babylon.js (`v9.x`) and Three.js (`r186`) along two concrete axes:

1. **WebGPU CPU-per-draw-call leadership**: In independent `endel/webgpu-webgl-benchmarks` runs (Chrome 151, Apple M1 Pro, Oct 2026) rendering **5,000 separate animated meshes on WebGPU**, PlayCanvas `2.22.2` spent **`12 ms` CPU/frame** compared to **`24 ms`** for Babylon.js `9.26.0` and **`29 ms`** for Three.js `r186` — and PlayCanvas `2.23.0` (Oct 2026) then delivered an additional **3.1–4.0x WebGPU speedup** on the same scene and browser ([Babylon.js Forum Oct 13, 2026](https://forum.babylonjs.com/t/webgpu-cpu-cost-per-draw-call-in-9-29-9-30-and-which-small-prs-would-you-welcome/64298); [PlayCanvas Forum `v2.23.0`](https://forum.playcanvas.com/t/engine-v2-23-0/42641)).
2. **Open-source 3D Gaussian Splatting stack (`SOG` + `SuperSplat`)**: Starting in `v2.11.0` (Sep 2025), PlayCanvas open-sourced **SOG (Spatially Ordered Gaussians)** — a Morton-ordered, WebP-backed format compressing a 1 GB / 4M-Gaussian PLY scan down to **42 MB** (~95% reduction, 2–3x smaller than Compressed PLY) using WebGPU instead of CUDA — paired with the MIT-licensed browser editor **SuperSplat**, `@playcanvas/splat-transform` CLI, and `v2.20.0` streamed VR LOD Gaussian splats ([PlayCanvas SOG Blog](https://blog.playcanvas.com/playcanvas-open-sources-sog-format-for-gaussian-splatting/); [SuperSplat](https://playcanvas.com/products/supersplat); [PlayCanvas Forum `v2.20.0`](https://forum.playcanvas.com/t/engine-v2-20-0/42387)).

For **ROC Arcade (`#28437`)** and **`id`**, PlayCanvas's MIT runtime (`@playcanvas/engine` / PlayCanvas React / Web Components) is an attractive zero-royalty browser WebGPU host, **provided** we decouple completely from PlayCanvas's commercial hosted Editor (free for public projects, paid for private ones) and author scenes/cartridges via code, glTF, or open SOG/SPZ assets ([Cinevva 2026 Web Engine Comparison](https://app.cinevva.com/blog/2026-06-09-web-game-engines-2026-comparison)).

## 2. Release Progression (`v2.11.0` → `v2.24.0`, 2025–2026)

| Release | Date | Headline Technical Milestones | Ecosystem Impact |
| :--- | :--- | :--- | :--- |
| **`v2.11.0`** | Sep 2025 | Open-sourced **SOG (Spatially Ordered Gaussians)** format (`GSplatComponent`, Morton order for zero-parse GPU upload, WebGPU compression via `@playcanvas/splat-transform` replacing CUDA-only SOGS) | Made PlayCanvas + MIT **SuperSplat** the reference web Gaussian Splatting runtime; 1 GB PLY → 42 MB `.sog` ([PlayCanvas SOG Blog](https://blog.playcanvas.com/playcanvas-open-sources-sog-format-for-gaussian-splatting/)) |
| **`v2.20.0`** | Jun 23, 2026 | Public `JointComponent` with typed joint constraints; ragdoll physics; procedural day/night IBL sky (ESM); UI texture-alpha masking; **VR LOD Gaussian splats** in VR, WebGL, and WebGPU (via streamed SOG) | Matured physics joints, UI clipping, and streamed LOD splats for XR/WebGPU ([PlayCanvas Forum `v2.20.0`](https://forum.playcanvas.com/t/engine-v2-20-0/42387)) |
| **`v2.23.0`** | Oct 1, 2026 | Major WebGPU draw-call overhead reduction (**3.1–4.0x faster** on WebGPU vs. `v2.22.6` in `endel/webgpu-webgl-benchmarks`) | Cemented PlayCanvas's lead in WebGPU CPU-bound draw-call throughput ([PlayCanvas Forum `v2.23.0`](https://forum.playcanvas.com/t/engine-v2-23-0/42641); [Babylon.js Forum](https://forum.babylonjs.com/t/webgpu-cpu-cost-per-draw-call-in-9-29-9-30-and-which-small-prs-would-you-welcome/64298)) |
| **`v2.24.0`** | Nov 9–10, 2026 | Continued WebGPU/WebGL2 runtime refinement (`0d07e10`), promoted to Editor default Nov 16, 2026 | Stable late-2026 production baseline ([GitHub Releases](https://github.com/playcanvas/engine/releases); [PlayCanvas Forum `v2.24.0`](https://forum.playcanvas.com/t/engine-v2-24-0/42778)) |

## 3. WebGPU & 3D Engine Comparison Matrix (Late 2026)

| Dimension | PlayCanvas `v2.22`–`v2.24` | Babylon.js `v9.26`–`v9.40` | Three.js `r186` |
| :--- | :--- | :--- | :--- |
| **License & Editor** | **MIT** engine & SuperSplat; **commercial hosted Editor** (paid for private projects) ([Cinevva](https://app.cinevva.com/blog/2026-06-09-web-game-engines-2026-comparison); [SuperSplat](https://playcanvas.com/products/supersplat)) | **Apache-2.0** engine + free open Inspector v2 / web editor ([Cinevva](https://app.cinevva.com/blog/2026-06-09-web-game-engines-2026-comparison)) | **MIT** rendering library (~150 KB core); bring-your-own editor/ECS/physics ([Cinevva](https://app.cinevva.com/blog/2026-06-09-web-game-engines-2026-comparison)) |
| **WebGPU 5k Animated Meshes (M1 Pro, Chrome 151)** | **`12 ms`** CPU/frame in `v2.22.2` (+ **3.1–4.0x faster** in `v2.23.0`) ([Babylon.js Forum](https://forum.babylonjs.com/t/webgpu-cpu-cost-per-draw-call-in-9-29-9-30-and-which-small-prs-would-you-welcome/64298)) | `24 ms` CPU/frame in `v9.26.0` (plain defaults; WebGL2 was 1.5–1.9x cheaper per draw than WebGPU) ([Babylon.js Forum](https://forum.babylonjs.com/t/webgpu-cpu-cost-per-draw-call-in-9-29-9-30-and-which-small-prs-would-you-welcome/64298)) | `29 ms` CPU/frame in `r186` ([Babylon.js Forum](https://forum.babylonjs.com/t/webgpu-cpu-cost-per-draw-call-in-9-29-9-30-and-which-small-prs-would-you-welcome/64298)) |
| **Physics** | `JointComponent` + Ammo/external physics integration | Built-in **Havok Wasm** physics ([Cinevva](https://app.cinevva.com/blog/2026-06-09-web-game-engines-2026-comparison)) | External (Rapier Wasm, Jolt, Box3D) |
| **Gaussian Splatting** | First-class **SOG** / streamed VR LOD splats + SuperSplat + Blender plugin ([PlayCanvas SOG](https://blog.playcanvas.com/playcanvas-open-sources-sog-format-for-gaussian-splatting/); [Radiance Fields Nov 2026](https://radiancefields.substack.com/p/gaussian-splatting-in-november-2026)) | Supported via engine loaders | Native Gaussian splat renderer added in `r186` (Sep 2026) ([Cinevva](https://app.cinevva.com/blog/2026-06-09-web-game-engines-2026-comparison)) |

## 4. Gaussian Splatting Format Landscape & Trade-Offs (Late 2026)

By November 2026, Gaussian Splatting moved from third-party plugins into native DCC and engine pipelines — creating an active format race ([Gaussian Splatting in November 2026](https://radiancefields.substack.com/p/gaussian-splatting-in-november-2026)):

- **SOG / Animated SOG (PlayCanvas)**: Morton-ordered, WebP-compressed `.sog` (or unbundled `.json` + `.webp`), WebGPU-compressible via `@playcanvas/splat-transform`, supported by PlayCanvas, SuperSplat, Viz Engine 5.6, and KIRI Engine's Blender importer.
- **SPZ 4**: Read natively by Blender `5.3`, Unity Gaussian Splatting `2.0.0`, and UEFN `43.00` (experimental).
- **Emerging standards**: 3D Tiles `KHR_gaussian_splatting` glTF and MPEG's browser-decoded **GS4** (V-PCC video-coded 2D maps) and **GS5** (G-PCC native 3D coding).
- **Operational caveat**: Streamed VR LOD splats in PlayCanvas `v2.20.0+` specifically require the **streamed SOG** layout rather than a single monolithic `.sog` bundle ([PlayCanvas Forum `v2.20.0`](https://forum.playcanvas.com/t/engine-v2-20-0/42387)).

## 5. Failure Modes & Governance Caveats

1. **Hosted Editor lock-in**: Using the PlayCanvas web Editor for private projects introduces a paid SaaS dependency and proprietary scene JSON workflow; teams wanting 100% local, Git-versioned, Nix-reproducible builds should consume `playcanvas` strictly as an npm/ESM library (`playcanvas/engine` MIT) with glTF/SOG assets.
2. **Benchmark caveats**: The `12 ms` vs. `24 ms` / `29 ms` WebGPU draw-call result measured default engine adapters (e.g., Babylon without frozen materials/meshes) on Apple M1 Pro / Chrome 151 — always profile against our actual ROC Arcade sprite/instanced-mesh batching patterns on mobile WebGL2/WebGPU before selecting a host renderer ([Babylon.js Forum](https://forum.babylonjs.com/t/webgpu-cpu-cost-per-draw-call-in-9-29-9-30-and-which-small-prs-would-you-welcome/64298)).
3. **WebGL2 fallback still matters**: Even in late 2026, WebGL2 remains the broad compatibility floor across older Android WebViews and Safari edge cases; PlayCanvas's dual WebGPU + WebGL2 backend preserves a single codebase across both.

## 6. Actionable Takeaways for ROC Arcade (`#28437`) and `id`

1. **Keep `wgpu` (Rust) as the primary native/Wasm ROC Arcade host, with PlayCanvas `v2.24` (code-only MIT) as a top browser-3D/splat candidate**: If `id` or ROC Arcade needs browser-native 3D scenes or photorealistic Gaussian Splat spaces without shipping a multi-megabyte Rust/Wasm 3D renderer, PlayCanvas `v2.24` via ESM (skipping the hosted Editor) offers the lowest WebGPU draw-call CPU overhead among JS engines.
2. **Adopt Morton-ordered `.sog` / streamed SOG for 3D captures in `id`**: Compressing 1 GB PLY captures to ~42 MB `.sog` files via WebGPU (`@playcanvas/splat-transform`) fits cleanly into `iroh-blobs` / Cloudflare R2 distribution without requiring CUDA GPUs on contributor machines.
3. **Audit draw-call CPU cost on WebGPU explicitly**: Babylon.js's late-2026 observation that its own WebGL2 path beat its WebGPU path by 1.5–1.9x on unoptimized draw calls is a vital warning for our own `wgpu` ROC Arcade host — WebGPU wins only when render bundles, instancing, or GPU-driven indirect draws minimize per-draw CPU bind-group churn.

## 7. Related Catalog Entries

- [Babylon.js `v8.0`–`v9.40`: WebGPU Frame Graph, Clustered Lighting & Havok Wasm](./babylonjs-v8-to-v940-2025-2026-webgpu-frame-graph-clustered-lighting-inspector-v2-cli-and-box3d-havok-wasm-vs-pixijs-3d-and-wgpu-for-roc-arcade-2026.md) — Direct Apache-2.0 full-engine counterpart with built-in Havok physics.
- [PixiJS `v8.18`–`v8.19` & PixiJS 3D (Nov 2026): WebGPU Compute Culling & Transient MSAA](./pixijs-v8-18-to-819-and-pixijs-3d-nov-2026-webgpu-compute-culling-transient-msaa-html-source-and-agent-skills-vs-phaser-4-and-littlejs-for-roc-arcade-2026.md) — 2D-first WebGPU browser renderer expanding into 3D.
- [`wgpu` & `naga` (2025–2026): Pure-Rust WebGPU, Vulkan/Metal/DX12 & WGSL](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md) — Native/Wasm Rust GPU host alternative for ROC Arcade.
- [Bevy `0.16`–`0.20`: ECS Relationships, GPU-Driven Rendering & Solari](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md) — Rust ECS engine contrast for GPU-driven WebGPU rendering.
- [Godot `4.8` (Dec 2026): Docks, Embedded 2D Edit & Texture Streaming](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md) — Native desktop/mobile open-source editor contrast against PlayCanvas's hosted web editor.
- [OpenMW `0.49.0`–`0.51.0`: C++/OSG Clean-Room Engine & Sandboxed Lua](./openmw-049-to-051-2025-2026-cpp-osg-sandboxed-openmw-lua-dehardcoded-combat-vfs-overlay-android-forks-and-gplv3-boundary-for-roc-arcade-2026.md) — Desktop C++ preservation engine contrast.
