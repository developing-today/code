# Starter: Phaser `v4.2.1` Beam RenderNodes and `Blocky`/CRT Filters for ROC Arcade (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `games-and-engines` (Lane 1, Batch 050)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Deep Dive (`r2`)**: [Phaser `v4.0.0`–`v4.2.1` & Beam WebGL Renderer Deep Dive](./phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md)

## Quick-Start & Architecture Checklist

1. **Target `phaser@4.2.1` + WebGL (Beam)**: Do not build new projects against the deprecated Canvas renderer; use `RenderNode` / `DrawingContext`, `SpriteGPULayer`, and `setTintMode(Phaser.TintModes.*)` directly.
2. **Chain `Blocky` → CRT Filter for Pixel Art**: Use Phaser 4's palette-preserving `Blocky` filter as the clean first pass before CRT scanline/curvature post-processing on high-DPI displays.
3. **Package Desktop Builds with Tauri**: Use Phaser Studio's Tauri (Rust system-webview) template rather than Electron for lightweight Steam/desktop arcade builds.
