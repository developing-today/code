# Kage vs. WGSL for 2D Arcade Shaders, CRT Post-Processing & Precompilation

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Ebitengine (v2.10.0): Pure-Go Desktop, `exp/vmhost` & 2D Arcade Architecture](./ebitengine-2d-purego-kage-wasm-android-2026.md)

## Scope & Research Questions

1. Compare Ebitengine's Go-subset **Kage** (`exp/shaderprecomp`) against **WGSL** (`wgpu`/`Naga`) and **Slang** (`librashader`) for 2D arcade sprite effects, palette swaps, and CRT scanline/curvature passes.
2. Measure shader compile hitching on cold start across WebGL2/WebGPU (Wasm), Android Vulkan/GLES, and desktop Metal/Vulkan.
3. Define a minimal portable shader contract for **ROC Arcade (`#28437`)** cartridges so visual filters stay decoupled from game logic.

## Initial Takeaways & Gaps

- **Takeaway**: Restricting 2D shaders to a small, precompilable fragment-only subset (like Kage) dramatically simplifies cross-backend transpilation and cuts first-frame jank.
- **Gap**: Needs `r2` benchmark comparing `exp/shaderprecomp`, `Naga` WGSL->GLSL/MSL, and `librashader` preset load times on Wasm and Android.
