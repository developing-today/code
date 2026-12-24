# Starter Draft: `sokol-zig` + `sokol-shdc` vs. `SDL3` (`SDL_GPU`) & `wgpu` for the `Roc` Arcade Host

- **Slug**: `sokol-zig-vs-sdl3-gpu-and-wgpu-for-roc-arcade-host-starter`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md`](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Goal

Benchmark a minimal 2D sprite-batch `Roc` Arcade host built on `sokol-zig` (`sg_view`, `sokol-shdc`, `SOKOL_WGPU` / `SOKOL_GLES3` / experimental `SOKOL_VULKAN`) against `SDL3` (`SDL_GPU`) and `wgpu` across Linux, macOS, Windows, Android, and `wasm32`.

## Open Questions for `r2` Promotion

1. What is the brotli `wasm32` size of a `sokol-zig` + `Roc` arcade shell compared to `wgpu` and `Defold`?
2. Is Sokol's Dec 2025 Vulkan backend stable enough for Linux/Android 2D arcade batching, or should native Linux default to GL/WebGPU?
3. How cleanly does `sokol-shdc` integrate into Nix builds (`floooh/sokol-tools-bin` vs. building from source)?
