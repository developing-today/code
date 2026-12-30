# Starter Draft: NAOMI Multiscreen, Per-Game Input Schemas & Battle Cable Linking Lessons for `Roc` Arcade

- **Slug**: `naomi-multiscreen-and-battle-cable-cabinet-linking-lessons-for-roc-arcade-starter`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md`](./flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Goal

Translate Flycast `v2.5`–`v2.7`'s arcade UX patterns—per-game input layouts (hiding unused touch buttons on Android), TATE rotation, match-code Battle Cable rooms, multiscreen layouts, and digital lamp/haptic broadcasts—into the `Roc` Arcade Catalog (`#28437`) cartridge manifest schema.

## Open Questions for `r2` Promotion

1. What minimal JSON/Roc manifest fields describe per-game arcade buttons, TATE orientation, and optional rumble/lamp outputs cleanly?
2. How should `Roc` Arcade match-code lobbies bridge `GGRS`/WebRTC rollback with simple room codes modeled after Flycast's Battle Cable server?
3. Can Android Google Auto Backup / `id` local-first sync store compact arcade NVRAM/high-score saves automatically?
