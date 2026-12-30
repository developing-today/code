---
slug: sdl3-shadercross-spirv-msl-dxil
title: "SDL_shadercross: Single-Source HLSL/SPIR-V to MSL/DXIL Shader Pipeline for SDL_GPU"
category: software-tools
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - sdl3-gpu-api-32-to-36-vulkan-metal-d3d12-2026.md
---

# `SDL_shadercross`: Single-Source HLSL/SPIR-V to MSL/DXIL Shader Pipeline for `SDL_GPU`

## Starter Summary

Pairing with [`SDL3` `SDL_GPU`](sdl3-gpu-api-32-to-36-vulkan-metal-d3d12-2026.md), **`SDL_shadercross`** compiles/transpiles single-source HLSL or SPIR-V shaders into Vulkan SPIR-V, Apple Metal MSL, and Direct3D 12 DXIL either offline at build time or at runtime.

## Key Questions for `r2` Promotion

1. **Offline Nix Build Integration**: Verify packaging `SDL_shadercross` offline CLI inside Nix flakes so CI precompiles SPIR-V/MSL/DXIL blobs with zero runtime compiler bloat.
2. **Comparison vs. `naga` (WGSL)**: Compare `SDL_shadercross` against `wgpu`'s `naga` for sharing shaders between native `SDL_GPU` and browser WebGPU.

## Primary Citations

- [GitHub — `libsdl-org/SDL`: `SDL_gpu.h`](https://github.com/libsdl-org/SDL/blob/main/include/SDL3/SDL_gpu.h)
