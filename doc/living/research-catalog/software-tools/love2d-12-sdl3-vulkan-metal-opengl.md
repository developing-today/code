---
slug: love2d-12-sdl3-vulkan-metal-opengl
title: "LÖVE 12.0 (2026): SDL3 Migration, Vulkan/Metal/OpenGL ES 3.0+ Backends & Windows OpenGL Floor"
category: software-tools
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - ../games-platforms/retroarch-121-runahead-vs-mister-fpga-latency-2026.md
---

# LÖVE `12.0` (2026): SDL3 Migration, Vulkan/Metal/OpenGL ES 3.0+ Backends & Windows OpenGL Floor

## Starter Summary

**LÖVE `12.0`** migrates to **SDL3** and raises its minimum graphics baseline to **OpenGL 3.3+, OpenGL ES 3.0+, Vulkan 1.0+, or Metal** (notably using desktop OpenGL rather than DirectX on Windows).

## Key Questions for `r2` Promotion

1. **SDL3 Input & Audio Latency**: Measure LÖVE `12.0`'s SDL3 gamepad polling and audio latency vs. Bevy `0.18` and raylib `6.0`.
2. **Web/Wasm & Android Packaging**: Verify current `love.js` / Emscripten WebGL2 status and Android 16 KB page-alignment support for LÖVE `12.0`.

## Primary Citations

- [LÖVE Forums — LÖVE 12 System Requirements & SDL3/OpenGL Discussion (Aug 2026)](https://love2d.org/forums/viewtopic.php?t=96869)
