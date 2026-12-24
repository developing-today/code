# Starter Synthesis: Miniquad Thin Wasm Bridge vs. `wgpu` & Sokol for ROC Arcade Host

- **Slug**: `miniquad-thin-wasm-bridge-vs-wgpu-and-sokol-for-roc-arcade-host-2026`
- **Category**: `games-and-engines`
- **Lane**: Lane 1 — Games & Engines
- **Status**: `r1` (starter synthesis)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Macroquad `0.4.16` & Miniquad `0.4.11` Deep Dive](./macroquad-0416-and-miniquad-0411-2025-2026-minimalist-rust-wasm-android-host-and-soundness-tradeoffs-2026.md)
  - [Sokol `sokol_gfx` Vulkan Resource Views & Zig/Rust Arcade Hosts](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md)
  - [`wgpu` & Naga Pure-Rust WebGPU/Vulkan/Metal/DX12 Layer](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)

## Key Takeaways

- **Miniquad** proves a pure-Rust cross-platform GPU/window host can compile in ~5s and run on Wasm with a tiny hand-written JS bridge (`gl.js`) and zero `wasm-bindgen` toolchain overhead.
- However, **Macroquad** carries unresolved global-mutable-static soundness issues (`GHSA-GG76-HG3V-5Q6C`), lacks headless server/CI separation, and omits Vulkan/WebGPU/compute.
- **ROC Arcade Takeaway**: Use `wgpu` (or `sokol` via C-ABI) for the production multi-backend host shell, while borrowing Miniquad's **minimalist JS import bridge** for lightweight browser cartridge previews and Nix-reproducible fast-compile dev loops.

## Open Gaps

- Measure `.wasm` gzip size delta between a `miniquad`-style raw JS bridge and a `wgpu` WebGL2/WebGPU ROC Arcade shell.
