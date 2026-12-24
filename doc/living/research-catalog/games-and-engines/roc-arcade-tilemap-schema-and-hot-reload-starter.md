# ROC Arcade Tilemap Schema, Binary Cartridge Packing & Hot-Reload Pipeline

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Tiled (1.11–1.12.2) & LDtk (1.5.x): 2D Level Pipelines for ROC Arcade](./tiled-and-ldtk-2d-level-pipelines-roc-arcade-2026.md)
  - [Ebitengine (v2.10.0): Pure-Go Desktop, `exp/vmhost` & 2D Arcade Architecture](./ebitengine-2d-purego-kage-wasm-android-2026.md)

## Scope & Research Questions

1. Design a minimal, zero-alloc binary tilemap + entity-table format compiled from Tiled `.tmj` (`1.12.2+`) or LDtk `.ldtkl` JSON for **ROC Arcade (`#28437`)** cartridges.
2. Specify a Tiled JavaScript export plugin and a Rust/Roc CLI compiler that validates entity enum types and tileset bounds at build time.
3. Design a file-watcher hot-reload loop so level edits in Tiled/LDtk appear live inside a running ROC Arcade host without restarting the cartridge state.

## Initial Takeaways & Gaps

- **Takeaway**: Compiling authoring-time JSON (`.tmj`/`.ldtkl`) into fixed-width binary chunks keeps Wasm/native cartridges tiny and eliminates runtime JSON parsing overhead.
- **Gap**: Needs `r2` prototype schema, Roc decoder module, and benchmark of binary size vs. raw `.tmj`/`.ldtk`.
