---
slug: wgpu-naga-host-pipeline-and-webgl2-fallback-for-roc-arcade
title: "Specifying a Lean wgpu + Naga Framebuffer Pipeline & WebGL2 Fallback for ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md
---

# Specifying a Lean `wgpu` + `Naga` Framebuffer Pipeline & `WebGL2` Fallback for `ROC Arcade`

## Starter Summary

Applies [`wgpu` & `Naga`'s pure-Rust Vulkan/Metal/DX12/WebGPU/WebGL2 architecture and tiered `MSRV 1.87`](wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md) to `ROC Arcade` (#28437) and `Super`.

## Key Questions for `r2` Promotion

1. **Wasm Size Budget**: Measure brotli-compressed Wasm size of `wgpu` with vs. without `webgl` (`Naga` `WGSL -> GLSL`) enabled.
2. **Android Vulkan Parity**: Verify swapchain resize and `16 KB` page alignment on Android Vulkan devices.

## Primary Citations

- [GitHub — `gfx-rs/wgpu`](https://github.com/gfx-rs/wgpu)
