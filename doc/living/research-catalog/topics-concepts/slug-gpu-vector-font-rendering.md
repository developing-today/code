---
slug: slug-gpu-vector-font-rendering
title: "Slug GPU Vector Font Rendering vs. MSDF/Bitmap Fonts in Arcade UIs"
category: topics-concepts
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - ../software-tools/defold-114-wasm-slug-vector-fonts-webgpu.md
  - ../software-tools/raylib-60-c99-arcade-host-wasm-roc.md
---

# Slug GPU Vector Font Rendering vs. MSDF/Bitmap Fonts in Arcade UIs

## Starter Summary

**Slug** evaluates quadratic Bézier font outlines directly in GPU fragment shaders using band-indexed curve textures (`RGBA16F` and `R32UI`), delivering resolution-independent, razor-sharp typography and COLRv1 color emoji without pre-baked bitmap atlases or MSDF corner artifacts. Its adoption in [Defold 1.14](../software-tools/defold-114-wasm-slug-vector-fonts-webgpu.md) highlights a growing shift in modern 2D/arcade engines away from WebGL 1 / GLES 2 constraints.

## Key Questions for `r2` Promotion

1. **GPU Compatibility & Fallbacks**: Which mobile Android GPUs and browser WebGL 2 / WebGPU implementations support `RGBA16F` + `R32UI` with acceptable fragment-shader cost, and what fallback strategy (MSDF vs. dynamic bitmap) is best for low-end devices?
2. **Patent / Licensing Status**: What are the current open-source vs. commercial licensing terms for Slug implementations vs. clean-room alternatives (Vello/Kurbo, ThorVG, HarfBuzz + MSDF)?
3. **Arcade HUD Performance**: How does Slug fragment cost scale on 60/120 Hz mobile displays with dense scoreboards, CJK glyphs, and dynamic zoom?

## Primary Citations

- [Defold 1.14.1 Beta Release Notes (Slug Vector Fonts)](https://forum.defold.com/t/defold-1-14-1-beta/83389)
