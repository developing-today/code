# Phaser `v4.0.0` "Caladan" to `v4.2.1` "Giedi" (`2025`–`2026`): Phaser Beam WebGL RenderNodes, Unified Filters, and Tauri Packaging vs. Excalibur & LittleJS

- **Tier**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1, Batch 050)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Starter (`r1`)**: [Phaser v4.2.1 Beam RenderNodes and Blocky/CRT Filters for ROC Arcade](./starter-phaser-v421-beam-rendernodes-and-blocky-crt-filters-for-roc-arcade-2026.md)
- **Related Catalog Entries**:
  - [Excalibur.js v1.0 TypeScript 2D Engine](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md)
  - [Defold 1.12 1.06 MB Wasm HTML5 Builds and WebGPU](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)

## Executive Summary

**Phaser v4** (MIT license) shipped its landmark **`v4.0.0` "Caladan"** release on **April 10, 2026**, followed by **`v4.2.0` / `v4.2.1` "Giedi"** on **July 9, 2026** ([Phaser v4.0.0 Changelog](https://phaser.io/download/release/v4.0.0/changelog); [Beam AI Animation / Phaser 4.2.1 Verification](https://sorceress.games/blog/beam-ai-animation-generator-from-image-walk-clip-2026); [Game Vibe Code Stack — Dec 2026](https://www.skillsdirectory.com/skills/alterlab-ieu-game-vibe-code)). The centerpiece of v4 is the **Phaser Beam** WebGL rendering architecture — replacing Phaser 3's rigid WebGL pipelines with composable **`RenderNode`** graphs and **`DrawingContext`** state management, unifying FX and Masks into a single **Filters** system, formally **deprecating the Canvas renderer**, and shipping substantial mobile WebGL performance gains (vendor/ecosystem reports cite up to 16× faster filters on mobile) ([Phaser 4 Shader Guide](https://phaser.io/news/2025/01/phaser-4-shader-guide); [Phaser Mega Update](https://phaser.io/news/2025/05/phaser-mega-update)).

## Key Architectural Shifts in Phaser `v4.0.0`–`v4.2.1`

| Area                                                | Phaser `v4.0.0`–`v4.2.1` Design                                                                                                                                                                                                                                                                                                                                                      | Breaking Changes & Trade-Offs                                                                                                                                                                  |
| :-------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Beam Renderer (`RenderNode` + `DrawingContext`)** | Modular WebGL state management, automatic batching, nested rendering, **`SpriteGPULayer`**, and **Phaser Compact Texture Atlas**                                                                                                                                                                                                                                                     | Replaces v3 WebGL Pipelines; **Canvas renderer deprecated**; `DynamicTexture`/`RenderTexture` now require explicit `render()` calls                                                            |
| **Unified Filters (FX + Masks)**                    | Single composable Filter API attachable to any GameObject or Camera: **`Blocky`** (palette-preserving single-sample pixelation for retro/CRT pipelines), **`Blend`** (all Canvas blend modes + HDR >1.0 overdriving), **`ImageLight`** (360°/gradient IBL), **`CombineColorMatrix`**, **`GradientMap`**, **`Key`**                                                                   | Specialized niche v3 filters were removed from core to keep bundle size smaller, shifting to a shareable shader-plugin model ([Phaser World 212](https://phaser.world/phaser-world-issue-212)) |
| **Tint, Shaders & Lighting**                        | Overhauled `setTintMode(Phaser.TintModes.{MULTIPLY,FILL,ADD,SCREEN,OVERLAY,HARD_LIGHT})` with proper partial-alpha `FILL` and `BitmapText` tinting; rewritten Shader game object supporting texture-atlas frames; **`v4.2+` directional cone lights** ([Phaser Cone Lights Spike](https://gamineai.com/blog/how-to-try-phaser-cone-lights-first-indie-flashlight-vision-spike-2026)) | `setTintFill()` removed; `Mesh` game object removed; `Point` replaced by `Vector2`                                                                                                             |
| **Desktop & Ecosystem**                             | Official **Tauri (Rust system-webview)** template for lightweight Steam/desktop packaging (smaller than Electron); Discord Activities support; React/Angular event-bus templates; TypeScript engines built atop v4 (e.g., BENNE, Oct 2026)                                                                                                                                           | Still a 2D-compositing WebGL engine (no WebGPU backend or built-in 3D yet); heavier bundle than LittleJS's 29 KB tree-shaken 2D core                                                           |

_Sources: [Phaser v4.0.0 Changelog](https://phaser.io/download/release/v4.0.0/changelog), [Phaser 4 Shader Guide](https://phaser.io/news/2025/01/phaser-4-shader-guide), [Phaser Mega Update](https://phaser.io/news/2025/05/phaser-mega-update), [Phaser World 212](https://phaser.world/phaser-world-issue-212)._

## Comparison: Phaser `v4.2.1` vs. Excalibur `v1.0` vs. Defold `1.12`

- **Phaser `v4.2.1`**: Richest battle-tested 2D WebGL compositing & Filter ecosystem (`Blocky` retro filter, `SpriteGPULayer`, Tauri desktop template, Discord Activities) — strong default for full-featured JS/TS 2D web games.
- **Excalibur.js `v1.0`**: TypeScript-first architecture with structured ECS/actors, multipass shaders, and CLI codemods ([Excalibur v1.0](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md)).
- **Defold `1.12`**: C++/Lua engine with 1.06 MB Wasm builds and a native **WebGPU** backend for cross-platform native+web games ([Defold 1.12](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)).

## Concrete Relevance to ROC Arcade Catalog (`#28437`)

1. **`Blocky` Palette-Preserving Filter Pattern**: Phaser 4's `Blocky` filter (sampling a single exact palette color per virtual pixel block before applying CRT scanline/curvature shaders) is the exact right two-stage shader pipeline for crisp pixel-art ROC Arcade games on high-DPI displays.
2. **Tauri Desktop Wrapper**: Phaser Studio's official Tauri template validates packaging web/Wasm arcade catalogs inside a tiny Rust system-webview shell for Steam/desktop distribution without Electron's Chromium bloat.

## Primary Sources

- [Phaser v4.0.0 "Caladan" Official Changelog (Apr 10, 2026)](https://phaser.io/download/release/v4.0.0/changelog)
- [Phaser 4 Shader Guide ("Phaser Beam", Jan 28, 2025)](https://phaser.io/news/2025/01/phaser-4-shader-guide)
- [Phaser Mega Update — v4 RC4, Mobile Gains & Tauri Template (May 26, 2025)](https://phaser.io/news/2025/05/phaser-mega-update)
- [Phaser World Issue 212 — Beam Architecture & Shader Plugins (Jan 13, 2025)](https://phaser.world/phaser-world-issue-212)
- [Phaser v4.2.1 "Giedi" & Cone Lights Ecosystem References (Jul–Dec 2026)](https://sorceress.games/blog/beam-ai-animation-generator-from-image-walk-clip-2026)
