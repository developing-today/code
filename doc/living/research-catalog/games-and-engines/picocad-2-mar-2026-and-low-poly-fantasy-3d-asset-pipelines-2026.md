---
title: "picoCAD 2 (Mar 2026) & Low-Poly Fantasy 3D Asset Pipelines"
lane: "games-and-engines"
batch: "lane1-b062"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "picocad"
  - "low-poly"
  - "fantasy-console"
  - "love2d"
  - "gltf"
  - "asset-pipeline"
---

# picoCAD 2 (Mar 2026) & Low-Poly Fantasy 3D Asset Pipelines

## Executive Summary

**picoCAD 2**—developed by Johan Peitz and published by Apskeppet—shipped on **March 16, 2026** (followed by `v2.1.0` on March 30, 2026) as a complete rewrite on top of **LÖVE (Love2D)** rather than PICO-8 or Picotron ([Itch.io](https://johanpeitz.itch.io/picocad2), [Steam](https://store.steampowered.com/app/3675940/picoCAD_2), [picoCAD 2 Devlog](https://johanpeitz.itch.io/picocad/devlog/939451/picocad-2-in-development)). By moving off PICO-8's strict runtime limits while retaining a tactile **192×192 UI resolution** and **128×128, 16-color** pixel-art texture budget, picoCAD 2 turns a charming PICO-8 toy into a practical low-poly asset authoring tool with **per-pixel depth sorting**, an **in-app texture editor**, **animation/motion tools**, and direct **GLTF, OBJ/MTL, GIF, and sprite sheet** export ([picoCAD Presskit](https://picocad.net/presskit/), [Lospec](https://lospec.com/software/picocad-2)).

For the **ROC Arcade Catalog (`#28437`)**, picoCAD 2 is directly relevant as a lightweight, low-friction 3D-to-2D and low-poly 3D asset generator that fits naturally into deterministic, palette-constrained game pipelines alongside [Picotron 0.2–0.3 Beta](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md) and [WASM-4 / Firefly Zero](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md).

## Key Architectural & Feature Shifts (picoCAD 1 -> picoCAD 2)

| Dimension           | picoCAD 1 (PICO-8)                        | picoCAD 2 (Mar 2026, Love2D)                                                                     | Impact on Asset Pipelines                                                              |
| ------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| Runtime Host        | PICO-8 virtual machine                    | Rewritten from scratch in **LÖVE (Love2D)**                                                      | Removes PICO-8 memory/token ceilings; runs natively on Windows (4 MB) & macOS (9.9 MB) |
| UI & Texture Budget | 128×128 UI; fixed PICO-8 16-color palette | **192×192 UI**; **128×128 PNG** with **16 customizable colors**                                  | Keeps retro discipline while supporting custom game palettes                           |
| Depth Sorting       | Painter's algorithm (frequent z-fighting) | **Per-pixel depth sorting**                                                                      | Clean intersecting geometry for both GLTF scenes and rendered sprite sheets            |
| Project Scale       | Tight PICO-8 project/mesh caps            | **No project limits**; folders + mesh hide/show/lock                                             | Supports multi-part characters, props, and modular tilesets                            |
| Authoring Tools     | External texture editing required         | Built-in **pixel-art texture editor**, **palette & shading editors**, **animation/motion tools** | Single-tool loop from blockout to animated turntable or sprite sheet                   |
| Export Targets      | OBJ/MTL, GIF                              | **GLTF**, **OBJ/MTL**, **GIF**, **sprite sheets**                                                | Direct drop-in for modern 3D engines (Bevy/Godot/Fyrox) and 2D retro hosts             |

Sources: [picoCAD 2 on Itch.io](https://johanpeitz.itch.io/picocad2), [picoCAD 2 on Steam](https://store.steampowered.com/app/3675940/picoCAD_2), [picoCAD 2 Devlog](https://johanpeitz.itch.io/picocad/devlog/939451/picocad-2-in-development), [picoCAD Presskit](https://picocad.net/presskit/), [Lospec](https://lospec.com/software/picocad-2).

## Technical Deep Dive

### 1. Why Love2D Instead of Picotron

Johan Peitz explicitly noted during development that picoCAD 2 was rewritten from scratch in **LÖVE (Love2D)** rather than targeting Picotron ([Devlog](https://johanpeitz.itch.io/picocad/devlog/939451/picocad-2-in-development)). This decoupled picoCAD 2's release cadence, native OS file-system integration, and rendering performance from Picotron's workstation runtime, yielding tiny native distributions (4 MB on Windows, 9.9 MB on macOS) at a \$14.95–\$14.99 price point with strong community reception (94% Very Positive across 176 Steam reviews; 4.9/5 on Itch.io) ([Steam](https://store.steampowered.com/app/3675940/picoCAD_2), [Itch.io](https://johanpeitz.itch.io/picocad2)).

### 2. Per-Pixel Depth Sorting & Shading Control

The original picoCAD relied on coarse face sorting, which forced artists to manually split intersecting primitives to avoid visual pops. picoCAD 2 introduces **per-pixel depth sorting** alongside dedicated **palette and shading editors**, eliminating z-fighting on intersecting low-poly meshes and making baked sprite-sheet exports substantially cleaner without post-processing in Aseprite or Blender ([picoCAD Presskit](https://picocad.net/presskit/), [Itch.io](https://johanpeitz.itch.io/picocad2)).

### 3. Dual-Track Export: GLTF vs. Pre-Rendered Sprite Sheets

picoCAD 2 bridges two distinct game pipelines:

- **3D Engine Track (`GLTF` / `OBJ+MTL`)**: Exports compact low-poly meshes with 128×128 nearest-neighbor pixel textures that import cleanly into Bevy, Godot, or custom WebGPU/wgpu hosts.
- **2D / Fantasy Console Track (`Sprite Sheets` / `GIF`)**: Uses the built-in **animation and motion tools** to render multi-angle or animated frames directly to sprite sheets, matching 2D fantasy console cartridges (such as Firefly Zero or ROC Arcade 2D hosts) without requiring a 3D rasterizer at runtime.

### 4. Licensing & Distribution Caveat

While picoCAD 2 is sold on both Itch.io and Steam, **Steam betas are Steam-only**, and **Itch.io purchases do not include a Steam key** ([Itch.io](https://johanpeitz.itch.io/picocad2)). Teams standardizing on automated asset pipelines should note which storefront build they pin.

## Relevance to ROC Arcade (`#28437`)

- **Starter Pipeline**: Pairs cleanly with [picoCAD 2 GLTF & Sprite-Sheet Pipeline for ROC Arcade (Starter)](./picocad-2-gltf-and-spritesheet-pipeline-for-roc-arcade-starter.md).
- **Palette Discipline**: The 128×128, 16-color PNG constraint maps naturally onto indexed-palette arcade ROMs and deterministic software blitters.
- **Cross-Engine Reuse**: A single picoCAD 2 source file can feed both a 2D sprite-sheet ROC Arcade cartridge and a 3D Bevy/Fyrox preview harness ([Bevy 0.18–0.20 Refresh](./bevy-018-to-019-2026-bsn-scenes-webgpu-and-ecs-relations-refresh-2026.md), [Fyrox 1.0 vs Bevy 0.20 & Godot 4.7](./fyrox-10-vs-bevy-020-and-godot-47-for-roc-arcade-tools.md)).

## References

- [picoCAD 2 on Itch.io](https://johanpeitz.itch.io/picocad2)
- [picoCAD 2 on Steam](https://store.steampowered.com/app/3675940/picoCAD_2)
- [picoCAD 2 in Development Devlog](https://johanpeitz.itch.io/picocad/devlog/939451/picocad-2-in-development)
- [picoCAD 2 on Lospec](https://lospec.com/software/picocad-2)
- [picoCAD Presskit](https://picocad.net/presskit/)
