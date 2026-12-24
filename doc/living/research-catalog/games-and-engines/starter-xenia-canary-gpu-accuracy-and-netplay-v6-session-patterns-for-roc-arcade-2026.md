# Starter: Xenia Canary GPU Accuracy and Netplay `v6` Session Patterns for ROC Arcade (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `games-and-engines` (Lane 1, Batch 050)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Deep Dive (`r2`)**: [Xenia Canary (`2025`–`Dec 2026`) & Netplay `v6.0.0` Deep Dive](./xenia-canary-2025-2026-xbox-360-vulkan-d3d12-shader-accuracy-apu-pacing-and-netplay-v6-2026.md)

## Key Patterns to Borrow for `roc-arcade-program`

1. **Exact Rational Audio Pacing**: Pace host audio pumps on exact rational intervals (like Xenia's `16000/3 us` fix) rather than truncated integer milliseconds to eliminate rhythm/arcade audio drift.
2. **Zero-Friction Session Invites**: Combine Discord Rich Presence / invite links with persistent player/device IDs (modeled on Xenia Netplay `v6.0.0`, backed by Iroh relays rather than UPnP port forwarding).
3. **Byte-Safe Path Handling**: Never assume external ROM/save/content paths are valid UTF-8; store raw OS paths and sanitize only for UI rendering.
