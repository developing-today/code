# Triforce Arcade Preservation & Dolphin 2603 Lessons for ROC Arcade (Starter Draft)

- **Slug**: `triforce-arcade-preservation-and-dolphin-2603-lessons-for-roc-arcade-starter`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter draft — queued for `r2` host/cabinet contract study)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related Articles**:
  - [Dolphin Emulator 2603–2609b Mainline Triforce & Security Lessons](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)
  - [Flycast v2.5–v2.7 Dreamcast/NAOMI Multiscreen & Battle Cable](./flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md)
  - [exA-Arcadia & JVS/JAMMA Arcade Hardware Standards](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)

## Research Questions for `r2`

1. **Console-to-Cabinet Adapter Boundary**: Document how Triforce's JVS/card-reader/credit I/O layers onto GameCube core hardware and map that separation to ROC Arcade's desktop/handheld/cabinet host profiles.
2. **Android Handheld Input & Adreno QA Checklist**: Codify automated checks for held-button drops and Vulkan/Adreno color-space bugs in ROC Arcade's Android shell.
3. **Deterministic Guest Clocks**: Ensure ROC Arcade's host-to-guest time ABI never exposes host timezone rules directly to game logic.
