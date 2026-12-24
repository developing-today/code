# GB Studio 4.3.3 Eject-Web-Template & Tilemap Debugger UX for ROC Arcade (Starter Draft)

- **Slug**: `gb-studio-433-eject-web-template-and-debugger-for-roc-arcade-starter`
- **Category**: ROC Arcade Web Packaging & Debugger UX
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [GB Studio v4.3.3 (Dec 2026): Live Tilemap Debugger, Eject Web Template & Web Template Plugins](./gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026.md)
  - [GB Studio 4.2–4.3.2 GBVM Bytecode, Web MIDI Music Editor & Plugin Manager (2026)](./gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Working Hypothesis

Modeling ROC Arcade's web export around a versioned default shell + composable **web template plugins** (with an explicit eject option) and a live **tilemap/overlay debugger** delivers creator customization without breaking upstream portal updates.

## Open Questions & Prototype Plan

1. Define the minimal hook contract for a ROC Arcade web-template plugin (custom bezels, touch overlays, leaderboard chrome).
2. Prototype a live tilemap/layer inspection overlay inside the ROC Arcade dev runner.
