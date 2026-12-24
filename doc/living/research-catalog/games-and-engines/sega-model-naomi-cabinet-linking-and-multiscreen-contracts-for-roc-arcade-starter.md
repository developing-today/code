# Starter Draft: Sega Model & NAOMI Cabinet Linking & Multiscreen Contracts for ROC Arcade

- **Slug**: `sega-model-naomi-cabinet-linking-and-multiscreen-contracts-for-roc-arcade-starter`
- **Category**: Retro & Classic 3D Arcade Hardware
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Article**: [Sega Model 1/2/3 & NAOMI 3D Arcade Hardware (2026)](./sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Scope & Hypothesis

Translate classic 1990s Sega arcade hardware capabilities—preserved in Supermodel `v0.4` and Flycast `v2.7`—into optional typed host effects for ROC Arcade:

- **Match-Code Cabinet Linking**: Map Flycast's Battle Cable / GGPO rollback model onto `id`/Iroh match-code rooms.
- **Peripheral & Multiscreen Effects**: Model rumble/force-feedback cues, cabinet indicator LEDs, and multi-viewport split/cockpit rendering as declarative host commands that degrade gracefully on phones and browsers.
