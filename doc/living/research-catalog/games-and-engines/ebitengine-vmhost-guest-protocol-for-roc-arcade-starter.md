# Starter Draft: Ebitengine `exp/vmhost` Guest Protocol & Headless Agent Testing for ROC Arcade

- **Slug**: `ebitengine-vmhost-guest-protocol-for-roc-arcade-starter`
- **Category**: ROC Arcade Host-Guest Protocol & Automated Testing
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Ebitengine v2.10 (v2.10.0–v2.10.7, Sep–Dec 2026): Pure Go Desktop, Application VM (`exp/vmhost`) & Shader Precompilation](./ebitengine-v210-2026-go-2d-retro-engines-purego-and-wasm-mobile-2026.md)
  - [SDL3 3.4 (2026): SDL_GPU API, App Callbacks, Vulkan/D3D12/Metal & Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Notes & Actionable Checklist

1. **Host-Stepped Guest Contract**: Model ROC Arcade's embedded/headless test mode on Ebitengine `exp/vmhost`: host injects input + tick steps, guest emits draw commands + per-player audio streams.
2. **GPU-less CI Fallback**: Unlike `exp/vmhost` (which still requires a host GPU), ensure ROC Arcade's headless harness supports a deterministic software/command-log oracle for CI runners without GPUs.
3. **Occluded-Window & TPS Guardrails**: Add regression tests for minimized/occluded-window memory stability (`ebiten#3686`) and integer-multiple TPS/refresh-rate frame pacing (`ebiten#4015`).
