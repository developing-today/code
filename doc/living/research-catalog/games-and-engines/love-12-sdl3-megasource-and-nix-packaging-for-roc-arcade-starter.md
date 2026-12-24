# LÖVE 12 SDL3 megasource & Nix Packaging for ROC Arcade (Starter Draft)

- **Slug**: `love-12-sdl3-megasource-and-nix-packaging-for-roc-arcade-starter`
- **Category**: SDL3 Native Host & Linux Packaging
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [LÖVE 12.0 SDL3 (3.4.10) Migration, megasource CMake Bundling & Linux AppImage Packaging (2026)](./love-12-sdl3-3410-migration-megasource-cmake-and-linux-packaging-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Apply LÖVE 12's SDL3 packaging lessons to ROC Arcade native builds:

1. **Pin SDL3 `>= 3.4.10` in Nix**: Guarantee uniform SDL3 versions across Linux/macOS/Windows devShells and CI.
2. **Self-Contained Linux Bundles**: Ship AppImage or Nix-bundled Linux artifacts so end users are never blocked by distro SDL3 lag.
