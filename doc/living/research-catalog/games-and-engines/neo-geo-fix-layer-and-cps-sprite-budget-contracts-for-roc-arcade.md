# Starter: Neo Geo Fix Layer & CPS Sprite-Budget Contracts for ROC Arcade

- **Slug**: `neo-geo-fix-layer-and-cps-sprite-budget-contracts-for-roc-arcade`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b053`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Deep-Dive**: [SNK Neo Geo MVS/AES & Capcom CPS-1/CPS-2: Classic 60 Hz Arcade Hardware Architecture (2026)](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)

## Research Questions to Resolve

1. **Dedicated Fix HUD Layer**: Should ROC Arcade's 2D draw list expose an explicit top-most `FixLayer` (fixed 8x8 tile/text grid, immune to camera scroll and sprite sorting) inspired by SNK's LSPC?
2. **Palette Brightness / Flash Channel**: How cheaply can our WGSL/SDL_GPU 2D sprite shader support a CPS-1/2-style 4-bit brightness/tint multiplier per palette or draw call for hit-flashes and screen fades?
3. **Budget Telemetry & Non-60.00 Hz Timing**: What per-frame sprite/draw-call soft ceilings should the debug HUD warn on, and how should our fixed-timestep accumulator handle `59.63 Hz`–`120 Hz` displays cleanly?

## Concrete Next Steps

- Prototype a `FixLayer` + `SpriteBatch` command split in the ROC Arcade renderer spec.
- Document a palette-brightness uniform contract and verify zero extra pipeline state switches.
