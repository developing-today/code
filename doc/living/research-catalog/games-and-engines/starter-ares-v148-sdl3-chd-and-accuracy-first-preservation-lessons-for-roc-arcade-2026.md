# Starter: `ares` `v148` SDL3, CHD, and Accuracy-First Preservation Lessons for ROC Arcade (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `games-and-engines` (Lane 1, Batch 050)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Deep Dive (`r2`)**: [`ares` (`v144`–`v148`) Preservation Refresh](./ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md)

## Preservation Host Checklist

1. **Standardize on SDL3 + CHD**: Match `ares v144+` and [MAME 0.285+](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md) by targeting SDL3 for unified cross-platform input/audio/display and CHD for lossless seekable archive formats.
2. **Reinitialize GPU State on Save-State Load**: Never restore CPU/memory snapshots without resetting/rebuilding renderer state (the exact N64 `paraLLEl-RDP` failure mode fixed in `ares v146`).
3. **Ship Native ARM64 Everywhere**: Build and symbolicate Windows ARM64 alongside macOS/Linux ARM64 in CI.
