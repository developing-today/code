---
title: "picoCAD 2 GLTF & Sprite-Sheet Pipeline for ROC Arcade (Starter)"
lane: "games-and-engines"
batch: "lane1-b062"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
---

# picoCAD 2 GLTF & Sprite-Sheet Pipeline for ROC Arcade (Starter)

> **Status**: `r1` starter draft seeded from [picoCAD 2 (Mar 2026) & Low-Poly Fantasy 3D Asset Pipelines](./picocad-2-mar-2026-and-low-poly-fantasy-3d-asset-pipelines-2026.md).

## Goal

Define a repeatable, deterministic asset workflow from **picoCAD 2** (`128×128`, 16-color palette PNG textures + per-pixel depth-sorted meshes) into both:

1. **2D ROC Arcade cartridges** via exported sprite sheets and indexed palettes.
2. **3D Bevy `0.20` / WebGPU preview harnesses** via exported **GLTF** meshes ([Bevy 0.18–0.20 Refresh](./bevy-018-to-019-2026-bsn-scenes-webgpu-and-ecs-relations-refresh-2026.md)).

## Open Design Questions

- Standardize sprite-sheet frame dimensions, pivot metadata, and palette-index validation against a cartridge manifest (similar to `firefly.toml`'s `[files]` SHA-256 + auto-conversion model in [Firefly Zero Multi-Language Wasm Cartridge ABI](./firefly-zero-zig-sdk-and-multi-language-wasm-cartridge-abi-2026.md)).
- Verify GLTF vertex-color / unlit material export flags from picoCAD 2 `v2.1.0` when loaded into Bevy `0.20` and Godot `4.x`.
- Document storefront pinning (Itch.io vs. Steam) for team reproducibility.
