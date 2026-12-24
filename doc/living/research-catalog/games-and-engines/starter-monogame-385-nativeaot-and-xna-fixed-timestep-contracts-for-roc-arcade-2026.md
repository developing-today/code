# Starter Draft: MonoGame `3.8.5` NativeAOT & XNA Fixed-Timestep Contracts for ROC Arcade

- **Category**: `games-and-engines`
- **Lane**: `research-library-lane1` (`lane1-b051`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Research**: [MonoGame `3.8.3`–`3.8.5` & FNA Deep Dive](./monogame-383-to-385-and-fna-2025-2026-nativeaot-dx12-vulkan-milestone-and-xna-indie-preservation-2026.md)

## Actionable Patterns for ROC Arcade (`#28437`)

1. **Strict `Update` / `Draw` Separation**: Preserve XNA/MonoGame/FNA's strict fixed-timestep `Update` vs. pure `Draw` split inside ROC Arcade's host ABI, including explicit `is_running_slowly` frame-skip caps to avoid spiral-of-death lag on low-power Android/web devices.
2. **Pre-Baked Compressed Assets**: Pre-compress textures and validate gamepad mappings across Android/iOS/desktop hosts in CI (mirroring MonoGame `3.8.4`).
