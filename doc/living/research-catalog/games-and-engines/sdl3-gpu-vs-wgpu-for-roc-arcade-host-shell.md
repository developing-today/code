---
slug: sdl3-gpu-vs-wgpu-for-roc-arcade-host-shell
title: "Comparing SDL3 (SDL_GPU) vs. wgpu for #28437 ROC Arcade Host Shells (Linux, Android, Wasm)"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - sdl3-32-to-34-sdl-gpu-vulkan-d3d12-metal-and-android-jni-pinning-2026.md
---

# Comparing `SDL3` (`SDL_GPU`) vs. `wgpu` for `#28437` ROC Arcade Host Shells (Linux, Android, Wasm)

## Starter Summary

Compares [`SDL3` (`SDL_GPU` `3.4.x`)](sdl3-32-to-34-sdl-gpu-vulkan-d3d12-metal-and-android-jni-pinning-2026.md) against pure-Rust `wgpu` + `winit` for building `#28437` ROC Arcade native, Android, and Wasm host shells.

## Key Questions for `r2` Promotion

1. **Gamepad & Audio Ergonomics**: Evaluate `SDL3`'s battle-tested controller DB vs. Rust `gilrs` + `cpal`.
2. **Packaging & Pinning**: Verify NixOS + Android Gradle atomic Java/native version pinning for `SDL3`.

## Primary Citations

- [GitHub — `libsdl-org/SDL` `SDL_gpu.h`](https://github.com/libsdl-org/SDL/blob/main/include/SDL3/SDL_gpu.h)
