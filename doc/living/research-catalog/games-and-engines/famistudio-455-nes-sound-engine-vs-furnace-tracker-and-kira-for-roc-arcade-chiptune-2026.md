# FamiStudio `4.5.5` NES Sound Engine vs. Furnace Tracker & Kira for ROC Arcade Chiptune

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`, `lane1-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`, `Refs #28437`

## Core Question

How should ROC Arcade (`#28437`) position **FamiStudio `4.5.5`** alongside **Furnace Tracker** and **Kira** in its chiptune and retro-arcade audio authoring pipeline?

## Pipeline Positioning

- **FamiStudio `4.5.5`**: Best entry point for NES/Famicom 2A03 + expansion-chip music (piano-roll DAW, mobile/Android 16 KB-aligned app, text/NSF/VGM export, explicit byte-budget warnings).
- **Furnace Tracker (`0.6.8`–`0.7`)**: Best for authentic arcade FM/PSG sound chips (YM2151, YM2612, Neo Geo, CPS) and ultra-compact command-stream playback.
- **Kira (Rust)**: Best host-side runtime mixer for beat-synced transitions, SFX ducking, and hybrid modern/chiptune playback.

## Related Research

- Primary deep dive: [FamiStudio (`4.4.x`–`4.5.5`, 2025–2026)](./famistudio-44-to-455-2025-2026-nes-chiptune-daw-sound-engine-dpcm-bank-switching-vgm-and-android-16kb-2026.md)
- Companion audio research: [Furnace Tracker (`0.6.8`–`0.7`)](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md) and [Kira Rust Expressive Game Audio](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
