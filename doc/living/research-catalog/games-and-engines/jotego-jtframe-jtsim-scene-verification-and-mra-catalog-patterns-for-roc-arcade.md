# Starter Draft: JOTEGO `JTFRAME` `jtsim` Scene Verification & Auto-Generated Catalog Patterns for ROC Arcade

- **Slug**: `jotego-jtframe-jtsim-scene-verification-and-mra-catalog-patterns-for-roc-arcade`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b052`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Deep-Dive**: [JOTEGO `jtcores`/`JTFRAME`, SuperStation One & Analogue Pocket `openFPGA` (2026)](./jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026.md)
- **Related Articles**:
  - [MAME Lua Plugin & CHD Catalog Patterns for ROC Arcade](./mame-lua-plugin-and-chd-catalog-patterns-for-roc-arcade.md)
  - [exA-Arcadia 4-Slot Cartridge & JVS Cabinet Lessons for ROC Arcade](./exa-arcadia-4-slot-cartridge-and-jvs-cabinet-lessons-for-roc-arcade.md)

## Evaluation Scope

Adopt three proven preservation-engineering practices from **JOTEGO `jtcores`/`JTFRAME`** into **ROC Arcade Catalog (`#28437`)**:

1. **Source-Generated Catalog Index**: Generate the canonical ROC Arcade game list directly from cartridge source manifests during build (mirroring `jtbin/game_list`).
2. **Named Scene Verification (`ver/<scene>`)**: Store small deterministic state+input scene fixtures per cartridge to catch rendering/physics/audio regressions automatically (mirroring `jtsim -s <scene>`).
3. **Uniform Cabinet Operator Controls**: Standardize Service (`F2`), Reset (`F3`), Pause (`P`), Coin/Start, and per-cartridge control sheets across all ROC Arcade titles.

## Open Questions to Verify in Next Pass

1. **Manifest Schema**: Align cartridge metadata fields (title, genre, year/version, players, resolution, controls, SHA-256) with `doc/roc-arcade-program/`.
2. **Fixture Storage Budget**: Keep `ver/<scene>` fixtures tiny (<64 KB compressed) so dozens of cartridges can run golden-scene checks in under 5 seconds in CI.
