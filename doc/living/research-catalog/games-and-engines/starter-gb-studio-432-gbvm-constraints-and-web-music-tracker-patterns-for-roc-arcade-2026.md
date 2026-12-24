# Starter Draft: GB Studio `4.3.2` GBVM Constraints & Web Music Tracker Patterns for ROC Arcade

- **Category**: `games-and-engines`
- **Lane**: `research-library-lane1` (`lane1-b051`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Research**: [GB Studio `4.2`–`4.3.2` Deep Dive](./gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md)

## Actionable Patterns for ROC Arcade (`#28437`)

1. **Standalone Browser Asset Editors**: Follow GB Studio `4.3.0`'s `music.gbstudio.dev` pattern—ship zero-install browser chiptune/tile editors with Web MIDI input that emit the exact immutable data files consumed by ROC Arcade cartridges.
2. **Deterministic Scene-Load Contracts**: Add headless first-frame snapshot assertions in ROC Arcade tests to catch off-screen entity flicker on scene transitions (the exact `4.2.2` regression class).
