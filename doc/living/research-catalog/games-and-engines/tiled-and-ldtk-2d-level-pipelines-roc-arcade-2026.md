# Tiled (1.11–1.12.2, 2025–2026) & LDtk (1.5.x): 2D Tilemap & World-Editor Pipelines for Retro and Modern Arcade Engines

- **Status**: `r2` (Deep Research)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [ROC Arcade Tilemap Schema & Hot-Reload Pipeline (Starter)](./roc-arcade-tilemap-schema-and-hot-reload-starter.md)
  - [Ebitengine (v2.10.0): Pure-Go Desktop, `exp/vmhost` & 2D Arcade Architecture](./ebitengine-2d-purego-kage-wasm-android-2026.md)
  - [ROC Arcade WASM-4 Inspired Memory-Mapped Cartridge ABI](./roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi.md)

## 1. Executive Summary & Scope

2D arcade, platformer, and top-down games rely on dedicated external level editors to decouple content authoring from engine runtimes. **Tiled** (C++/Qt, GPLv2+) and **LDtk — Level Designer Toolkit** (TypeScript/Haxe/Electron, MIT, by Sébastien Benard / Deepnight Games) are the two dominant open-source 2D level editors. In 2026, **Tiled `1.12.0` (Mar 13, 2026) and `1.12.2` (May 27, 2026)** delivered a rewritten Properties view, list-valued custom properties, Oblique map orientation, layer blend modes, capsule collision objects, and expanded JavaScript scripting/world APIs—while **LDtk** remains the benchmark for rapid **IntGrid + Auto-Layer** rule-driven level design and strongly typed JSON entity schemas.

## 2. Architecture & Data Format Comparison

| Dimension                    | Tiled (`1.12.2`, May 2026)                                                                                        | LDtk (`1.5.x`)                                                                                        |
| :--------------------------- | :---------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------- |
| **Primary Data Formats**     | `.tmx` (XML), `.tmj` (JSON), `.tsx`/`.tsj` (tilesets), `.world`, Lua/tBIN/tIDE/GameMaker exports                  | Single `.ldtk` JSON or split `.ldtkl` per-level JSON + optional simplified PNG/CSV export             |
| **Map Geometries**           | Orthogonal, Isometric, Staggered, Hexagonal, and **Oblique** (`1.12.0` `#2917`)                                   | Orthogonal grid-based (optimized for platformers, metroidvanias, top-down RPGs/arcade)                |
| **Auto-Tiling**              | Wang/Terrain Brush + Automapping rule maps                                                                        | Built-in **IntGrid + Auto-Layer** rules (auto-sized `1x1` to `9x9`, Biome Enums, Perlin/Modulo rules) |
| **Entity & Property Typing** | Custom Property Types (classes, enums, and **list-valued properties** in `1.12.0`), capsule/polygon/point objects | Strongly typed **Entities**, **Fields**, **Enums**, and **EntityRefs** directly reflected in JSON     |
| **Extensibility**            | Built-in **JavaScript scripting API** (custom exporters, tools, world/session/property-type APIs)                 | Custom post-save shell commands + official JSON schema for codegen                                    |
| **License & Tech Stack**     | GPLv2+ (editor), BSD-style/MIT ecosystem loaders; native C++/Qt binary (22–45 MB)                                 | MIT license; Haxe/JS/Electron desktop app                                                             |

## 3. History & 2025–2026 Evolution

- **Tiled (`1.11.1`–`1.12.2`, Jan 2025–May 2026)**:
  - `1.11.1`–`1.11.2` (Jan 2025): Added JavaScript Worlds API (`#3539`), `Object.setProperty` nested overload, Wayland startup fix, and GameMaker 2024 YY plugin fixes.
  - `1.12.0` (Mar 13, 2026): Shipped rewritten Properties view with direct widget interaction, **list-valued custom properties**, **Oblique map orientation** (`#2917`, skewing X/Y axes), **layer blending modes**, **capsule objects**, per-object opacity (`#4031`), `tBIN`/`tIDE` XML support, and expanded JS scripting (`tiled.session`, `MapEditor.selectedTool`, `TileMap.chunkSize`, custom property type APIs).
  - `1.12.2` (May 27, 2026): Patched list-property copy/paste (`std::nullptr_t` in TMX `#4514`) and class-member default resolution inside lists on export (`#4525`), plus fixed a `1.12.1` Properties view `updatesEnabled` regression (`#4506`) and long-standing Tile Animation Editor reload bugs (`#3923`).
- **LDtk (`1.4.x`–`1.5.x`)**:
  - Added **Biome Enums** tied to level fields, automatic `1x1`–`9x9` rule-size optimization, tag renaming, break-on-match with transparency/offsets, and simplified JSON exports (`__worldX`/`__worldY` cleanup). While core upstream desktop releases slowed relative to Tiled's active 2026 cadence, LDtk's versioned JSON schema and "Super Simple Export" remain heavily used across Rust (`bevy_ecs_ldtk`), Godot, Defold, GDevelop, and custom engines.

## 4. Design Trade-Offs & Failure Modes

- **Tiled Pitfalls**:
  - **GID Bit-Packing & External Tilesets**: Tile IDs pack flip/rotation flags in the top bits (`0x80000000` etc.) and use 1-based Global IDs (`firstgid`) across external `.tsx`/`.tsj` files—a frequent source of off-by-one and hot-reload bugs in custom parsers.
  - **TMX vs. TMJ Drift**: Maintaining XML (`.tmx`) parsers in Rust/Roc/Zig is needlessly verbose; standardize on JSON (`.tmj`/`.tsj`) or write a small Tiled JS export plugin that emits a flat binary/JSON cartridge chunk.
  - **List-Property Edge Cases**: Upgrade to `>= 1.12.2` before using list-valued custom properties to avoid the `1.12.0`/`1.12.1` copy/paste `std::nullptr_t` serialization bug (`#4514`).
- **LDtk Pitfalls**:
  - **Orthogonal-Only & Electron Footprint**: No isometric/hexagonal/oblique map support; Electron runtime is heavier than Qt/C++ Tiled on modest Linux/Nix setups.
  - **Large Single-JSON Diffs**: Storing an entire multi-level world in one `.ldtk` file creates noisy Git diffs unless "Save levels in separate files" (`.ldtkl`) is enabled.

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources)**:
  - Tiled `1.12.0` (Mar 13, 2026) and `1.12.2` (May 27, 2026) features, bug fixes (`#4514`, `#4525`, `#4506`), and release artifacts (`AppImage`, macOS universal/Intel, Windows MSI) are directly verified in [mapeditor.org 1.12](https://www.mapeditor.org/2026/03/13/tiled-1-12-released.html), [mapeditor.org 1.12.2](https://www.mapeditor.org/2026/05/27/tiled-1-12-2-released.html), and [mapeditor/tiled GitHub Releases](https://github.com/mapeditor/tiled/releases).
  - LDtk Biome Enums, automatic `1x1`–`9x9` auto-layer rule sizing, and JSON cleanup are directly verified in [deepnight/ldtk GitHub Releases](https://github.com/deepnight/led/releases) and [ldtk.io](https://ldtk.io/download/).
- **Speculation / Open Questions**:
  - Whether LDtk will receive a major `2.0` rewrite or remain in maintenance mode while Tiled continues expanding scripting and map-type features.

## 6. Cross-Platform, Wasm & Android Implications

- **Zero Runtime Footprint**: Both editors are authoring-time tools; neither ships inside Wasm or Android game binaries.
- **Cartridge Compilation**: For **Wasm / ROC Arcade (`#28437`)** cartridges where binary size and zero-alloc startup matter, raw `.tmj`/`.ldtk` JSON should be compiled at build time (e.g., via a Roc/Rust build step or Tiled JS exporter) into compact, fixed-width binary tile arrays + packed entity tables (`u16` tile IDs, RLE/zstd or raw byte slices) loadable directly into linear Wasm memory.

## 7. Relevance to `developing-today/code` (`ROC Arcade #28437`, `Roc`, `Nix`)

- **Recommended ROC Arcade Level Pipeline**:
  - Use **LDtk** (with separate `.ldtkl` files) for fast orthogonal arcade/platformer/dungeon levels where IntGrid collision layers + auto-tiling eliminate manual tile painting.
  - Use **Tiled `1.12.2+`** (`.tmj` JSON + custom JS exporter) whenever oblique/isometric/hex maps, capsule collision shapes, or custom binary cartridge exporters are needed directly from the editor's "Export" button.
- **Schema Codegen**: Both `.tmj` and `.ldtk` JSON schemas can drive deterministic **Roc** or **Rust** codegen (`roc-arcade-tilemap` build tool) so invalid entity fields or missing tileset indices fail at compile time rather than mid-game.

## 8. Primary Citations

1. [Tiled 1.12 Release Announcement (Mar 13, 2026)](https://www.mapeditor.org/2026/03/13/tiled-1-12-released.html)
2. [Tiled 1.12.2 Release Announcement (May 27, 2026)](https://www.mapeditor.org/2026/05/27/tiled-1-12-2-released.html)
3. [mapeditor/tiled Official GitHub Releases](https://github.com/mapeditor/tiled/releases)
4. [deepnight/ldtk Official GitHub Releases](https://github.com/deepnight/led/releases)
5. [LDtk Downloads & Official Site](https://ldtk.io/download/)
