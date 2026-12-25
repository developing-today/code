---
slug: sdl3-sdl-gpu-vs-wgpu-host-backend-for-roc-arcade
title: "Comparing SDL3 (SDL_GPU) vs. wgpu as the Native/Android/Wasm Host Backend for ROC Arcade (#28437)"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md
---

# Comparing `SDL3` (`SDL_GPU`) vs. `wgpu` as the Native/Android/Wasm Host Backend for `ROC Arcade` (`#28437`)

## Starter Summary

Contrasts [`SDL3` `3.4` (`SDL_GPU` + `SDL_AppIterate`)](sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md) against pure-Rust `wgpu` (`WGSL` + `winit`) for the `ROC Arcade` (`#28437`) host shell.

## Key Questions for `r2` Promotion

1. **Binary Size & Build Simplicity**: Compare Nix build closure, Android `16 KB` APK size, and browser Wasm bundle size (`SDL3` Emscripten vs. `wgpu` WebGPU/WebGL2).
2. **Shader Workflow**: Weigh `SDL_shadercross` (HLSL -> `SPIR-V`/`DXIL`/`MSL`) vs. single-source `WGSL`.

## Primary Citations

- [GitHub — `jfalcon/gl-base` (`SDL3` + `SDL_GPU`)](https://github.com/jfalcon/gl-base)
