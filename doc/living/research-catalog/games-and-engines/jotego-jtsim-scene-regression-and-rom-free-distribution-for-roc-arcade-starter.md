# JOTEGO jtsim Scene Regression & ROM-Free Distribution for ROC Arcade (Starter Draft)

- **Slug**: `jotego-jtsim-scene-regression-and-rom-free-distribution-for-roc-arcade-starter`
- **Category**: Arcade Catalog Governance & Automated Verification
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [JOTEGO jtcores (1,250+ Titles, Sep 2026): Multi-Target FPGA Preservation, jtsim Scene Verification & KiCAD PCB Schematics](./jotego-jtcores-1250-titles-jtsim-scenes-and-kicad-pcb-preservation-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Port JOTEGO `jtcores`'s catalog-scale quality practices to `doc/roc-arcade-program/`:

1. **Source-Derived Catalog Index**: Enforce that human-readable game lists and downloadable JSON indexes are generated exclusively from per-game manifests.
2. **Per-Game Golden Scene Fixtures**: Standardize deterministic input-replay scene checks (analogous to `jtsim -s <scene>`) in CI for every ROC Arcade cartridge.
