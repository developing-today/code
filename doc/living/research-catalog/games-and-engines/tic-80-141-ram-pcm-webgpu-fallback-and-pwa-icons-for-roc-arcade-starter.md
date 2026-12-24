# TIC-80 v1.4.1 RAM PCM, WebGPU Fallback & PWA Icons for ROC Arcade (Starter Draft)

- **Slug**: `tic-80-141-ram-pcm-webgpu-fallback-and-pwa-icons-for-roc-arcade-starter`
- **Category**: Wasm Cartridge ABI & Web Arcade Delivery
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [TIC-80 v1.2.0–v1.4.1 (2026): Automatic WebGPU Player, Sokol Web Layer, 7680 Hz RAM-Poked PCM & Zig 0.17 Wasm](./tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Adopt three high-leverage TIC-80 `v1.2`–`v1.4.1` patterns in the ROC Arcade web player:

1. **Zero-Toggle WebGPU / WebGL2 Player**: Auto-select the WebGPU host bundle when `navigator.gpu` is available and silently fall back to WebGL2 otherwise.
2. **Memory-Mapped PCM Ring & Per-Game PWA**: Expose a fixed-rate RAM-poked PCM buffer across the Wasm ABI and generate per-cartridge iOS/Android PWA manifests with game-specific cover icons.
