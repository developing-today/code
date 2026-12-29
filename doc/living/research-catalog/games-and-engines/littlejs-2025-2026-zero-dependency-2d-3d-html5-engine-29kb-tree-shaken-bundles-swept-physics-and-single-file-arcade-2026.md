# LittleJS (`2025`–`2026`): Zero-Dependency 2D/3D HTML5 Engine, 29 KB Tree-Shaken Bundles, Swept Arcade Physics, and Single-File Delivery

- **Tier**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1, Batch 049)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Starter (`r1`)**: [LittleJS 29 KB Tree-Shaken HTML5 Arcade Cartridges for ROC Arcade](./starter-littlejs-29kb-tree-shaken-html5-arcade-cartridges-for-roc-arcade-2026.md)
- **Related Catalog Entries**:
  - [Excalibur.js v1.0 TypeScript 2D Engine](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md)
  - [Defold 1.12 1.06 MB Wasm HTML5 Builds and WebGPU](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)
  - [Macroquad 0.4.16 and Miniquad 0.4.11 Minimalist Rust/Wasm Host](./macroquad-0416-and-miniquad-0411-2025-2026-minimalist-rust-wasm-android-host-and-soundness-tradeoffs-2026.md)

## Executive Summary

**LittleJS** (`KilledByAPixel/LittleJS`, MIT license) by Frank Force is a zero-dependency HTML5/WebGL game engine engineered for ultra-small bundle sizes, fast arcade physics, and zero-friction browser/mobile deployment ([LittleJS GitHub](https://github.com/KilledByAPixel/LittleJS); [Best of JS — LittleJS](https://bestofjs.org/projects/littlejs)). Across 2025–2026 (including LittleJS Game Jam 2 in late 2025 and Game Jam 3 "ZIGZAG" in Oct–Nov 2026), LittleJS expanded from a pure 2D WebGL sprite engine into a unified **2D/3D engine ("LittleJS 3D")** that shares the same canvas, object hierarchy, timers, and physics model across 2D and 3D while keeping tree-shaken Vite builds down to **~29 KB gzipped** for 2D games and **~72 KB gzipped** for lit 3D scenes ([Best of JS — LittleJS](https://bestofjs.org/projects/littlejs); [KilledByAPixel News](https://killedbyapixel.newgrounds.com/news)).

## Architecture & 2026 LittleJS 3D Capabilities

| Subsystem                            | Design & Verified Capabilities (`2025`–`2026`)                                                                                                                                                                                                                                                 | Trade-Offs / Failure Modes                                                                                                                       |
| :----------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------- |
| **Zero-Dependency Core & Packaging** | Runs directly from a single HTML file (`<script>` tag, no server needed), via `npm install littlejsengine` with full TypeScript types, or via Vite (`npx degit KilledByAPixel/LittleJS/examples/vite-starter`)                                                                                 | Global-namespace mode simplifies Js13k size coding but requires ES module imports for clean multi-team codebases                                 |
| **Bundle Size & Tree-Shaking**       | Full `littlejs.min.js` ~**165 KB gzipped**; Vite tree-shaking drops unused 3D/editor plugins to ~**29 KB gzipped** (2D) or ~**72 KB gzipped** (lit 3D); optional Js13k pipeline (Closure Compiler + UglifyJS + Roadroller)                                                                     | Debug build (`Esc` debug overlay, asserts, level editors) must be swapped for release build in CI to avoid shipping dev tools                    |
| **LittleJS 3D**                      | Built-in 3D renderer sharing the 2D canvas; 3D objects share physics, children, and timers with 2D; shape builders, extruded sprites/text, OBJ loading, glTF import/export, height-map terrain, voxel maps, mesh colliders, raycasts, and a 3D level editor with one-call prefab/level loading | Not a PBR/AAA scene-graph engine (no deferred lighting or skeletal animation pipeline comparable to Godot 4.x); optimized for stylized arcade 3D |
| **Arcade Physics**                   | Fast tilemap collision & raycasting (including one-way platforms that rotate with tiles), **swept bullet collision** (prevents tunneling for small fast projectiles), and high-count object collision                                                                                          | Axis-aligned/arcade-centric solver rather than full rigid-body constraint physics (like Jolt or Box2D joints)                                    |
| **Input & Mobile**                   | Mouse, keyboard, gamepad, and touch input out of the box, plus a customizable on-screen mobile gamepad                                                                                                                                                                                         | Touch layout still needs per-game ergonomics tuning for complex multi-button controls                                                            |
| **Learning & AI-Friendly Surface**   | 100+ single-file live-editable examples, 50+ LittleJS Arcade starter games (Breakout, Match-3, Platformer), and a small self-contained API tuned for LLM code generation                                                                                                                       | Compact API favors pragmatic arcade games over deeply abstracted ECS architectures                                                               |

_Sources: [LittleJS GitHub](https://github.com/KilledByAPixel/LittleJS), [Best of JS — LittleJS](https://bestofjs.org/projects/littlejs), [LittleJS Game Jam 3 Announcement](https://bsky.app/profile/ates.dev)._

## Comparison Against Web/Wasm Arcade Peers

| Engine                  | Typical Small 2D Web Payload (Gzipped) | Dependencies / Runtime        | Built-In 3D                | Best Fit for ROC Arcade (`#28437`)                                    |
| :---------------------- | :------------------------------------- | :---------------------------- | :------------------------- | :-------------------------------------------------------------------- |
| **LittleJS (MIT)**      | **~29 KB** (2D) / **~72 KB** (3D)      | Zero-dependency JS/TS + WebGL | Yes (unified 2D/3D)        | Ultra-fast instant-boot web arcade games & JS/TS reference baselines  |
| **Excalibur.js `v1.0`** | ~150–300+ KB                           | TypeScript/JS + WebGL2        | No (2D + lighting/shaders) | Structured TS 2D games needing ECS, multipass shaders & serialization |
| **Defold `1.12`**       | **~1.06 MB** Wasm                      | C++/Lua + WebGL/WebGPU        | Yes                        | Cross-platform native+web production games with Lua scripting         |
| **Macroquad `0.4.16`**  | ~150–400 KB Wasm                       | Rust + Miniquad               | Basic 3D                   | Minimalist Rust-compiled Wasm/Android arcade prototypes               |

_Cross-reference: See [Excalibur.js v1.0](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md), [Defold 1.12](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md), and [Macroquad 0.4.16](./macroquad-0416-and-miniquad-0411-2025-2026-minimalist-rust-wasm-android-host-and-soundness-tradeoffs-2026.md)._

## Concrete Relevance to ROC Arcade Catalog (`#28437`) & Cloudflare Edge

1. **Cold-Start Budget Benchmark**: LittleJS's **29 KB gzipped** 2D baseline sets the gold standard for instant-load browser arcade cartridges served over Cloudflare Pages/R2 — a single HTTP/3 round-trip on mobile networks. Any Roc-to-Wasm arcade host should benchmark its stripped Wasm runtime + host shim against this 30–100 KB envelope.
2. **Swept Projectile & One-Way Tilemap Patterns**: LittleJS's built-in swept bullet checks and rotating one-way tilemap platforms are high-value, low-complexity primitives to include directly in a standard `roc-arcade-program` physics helper module so game authors do not reinvent anti-tunneling math.
3. **Single-File Editable Example Browser**: LittleJS's 100+ single-file live-editable examples provide a clean UX template for the ROC Arcade Catalog playground — letting players inspect and fork small arcade cartridges directly in the browser.

## Primary Sources

- [KilledByAPixel/LittleJS — GitHub Repository](https://github.com/KilledByAPixel/LittleJS)
- [LittleJS — Best of JS Project Overview & Bundle Metrics](https://bestofjs.org/projects/littlejs)
- [KilledByAPixel's News (Game Jam Results)](https://killedbyapixel.newgrounds.com/news)
- [Little Ski — LittleJS Tutorial (Gamedev.js, Mar 2025)](https://gamedevjs.com/tutorials/little-ski-littlejs-game-tutorial/)
