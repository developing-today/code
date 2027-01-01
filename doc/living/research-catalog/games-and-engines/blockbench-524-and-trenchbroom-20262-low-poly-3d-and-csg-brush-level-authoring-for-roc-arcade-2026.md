# Blockbench `5.2.4` and TrenchBroom `2026.2`: Low-Poly 3D Rigging and CSG Brush Level Authoring for ROC Arcade (`#28437`)

- **Lane:** Research Library Lane 1 — Games & Engines (`#20785`, `#28437`)
- **Batch:** `research-library-lane1-b231-v1`
- **Snapshot date:** 2027-01-01
- **Scope:** External 3D model/animation authoring ([Blockbench `5.2.4`](https://github.com/JannisX11/blockbench)) and cross-platform CSG brush level authoring ([TrenchBroom `2026.2`](https://github.com/TrenchBroom/TrenchBroom/releases) through Dec 2026 commits) as reproducible, license-clean asset-pipeline front-ends feeding **ROC Arcade** glTF/OBJ/map importers.

## Comparison Matrix

| Editor                                                                                | Latest Verified State                                                            | Language / Stack                | License & Asset Ownership                                                                                       | Core Strength                                                                     | Key Trade-Off                                                                         |
| ------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------- | --------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| [Blockbench (`JannisX11/blockbench`)](https://github.com/JannisX11/blockbench)        | **`v5.2.4`** — _The Screen-Space Update [Patch 4]_ (late 2026; commit `a9603c8`) | JavaScript / Electron + web app | **GPL-3.0** core; explicit **plugin & theme exception** (proprietary/paid allowed); user owns all output assets | Cuboid + freeform low-poly mesh modeling, animation editor, plugin store          | Electron runtime footprint; GPL-3.0 covers editor source forks                        |
| [TrenchBroom (`TrenchBroom/TrenchBroom`)](https://github.com/TrenchBroom/TrenchBroom) | **`v2026.2`** (Aug 21, 2026) + Dec 13, 2026 release (`2c08545`)                  | C++                             | **GPL-3.0**; user owns `.map` / `.obj` outputs                                                                  | High-speed CSG brush editing, entity/FGD definitions, texture lock, `.obj` export | Quake-engine `.map` conventions (Standard / Valve 220); partial Quake 3 patch support |

## 1. Blockbench `5.2.4`: Low-Poly 3D & Plugin-Exception Model

- **Capabilities & ecosystem:** [Blockbench](https://github.com/JannisX11/blockbench) (6.4k stars, 597 forks) combines cuboid modeling (for crisp voxel-adjacent/Minecraft aesthetics) with low-poly mesh tools, a built-in animation editor, and a plugin store. External format loaders such as [`Fox-Model-Loader`](https://github.com/sdf123098/Fox-Model-Loader) (MIT) demonstrate third-party runtime consumption of Blockbench formats directly.
- **Licensing clarity:** Core source is **GPL-3.0**, but the project explicitly carves out a **plugin and theme exception** allowing external scripts and themes targeting the Blockbench API to be open source, proprietary, or paid — and explicitly confirms authors retain full ownership of exported models, textures, and animations.
- **ROC Arcade relevance:** Even without embedding Blockbench code, its **API plugin exception** is a practical governance blueprint for ROC Arcade authoring tools: keep the core editor copyleft or MIT while guaranteeing third-party importers/exporters and user-authored assets stay unencumbered.

## 2. TrenchBroom `2026.2` → Dec 2026: Modern CSG Brush Level Design

- **Major 2026 additions** ([TrenchBroom releases](https://github.com/TrenchBroom/TrenchBroom/releases)):
  - **`v2026.2` (Aug 21, 2026):** Added **Sweep Tool** (`#5321`), arch shape generator (`#5279`), flood-fill coplanar face selection (`#5299`), opposite coplanar face extrusion (`#5348`), and patch control-point editing tools (`#5307`, `#5311`, `#5312`).
  - **Late-2026 release (`2c08545`, Dec 13, 2026):** Added **Rock Shape** procedural generator (8 rock types including boulders, crystals, basalt columns, with seed & LOD control; `#5467`), **depth-sorted alpha-blended transparency** for brush faces/patches/entity models (`alphaFunc` / `qer_alphaFunc` in Quake 3 shaders), **brush stamping & 3D normal face movement** (`#5403`), entity selection by classname (`#5386`), search-box autocompletion (`#5577`), spandrel arch option (`#5442`), and imported **Neverball game config** (`#5615`, as of 2026-12-19).
- **Core architecture:** Supports Quake (Standard and Valve 220 formats), Quake 2, Quake 3 (partial), Hexen 2, Daikatana, and **Generic** custom-engine configurations via `.fgd`/`.def` entity definitions, plus unlimited undo/redo, issue browser with quick fixes, texture lock across CSG operations (`merge`, `subtract`, `intersect`), and **`.obj` export**.
- **ROC Arcade relevance:** Defining a lightweight **Generic TrenchBroom game config (`.cfg` + `.fgd`)** lets ROC Arcade 3D cartridges author greybox/low-poly levels with exact CSG geometry and typed entity properties — exporting clean `.map` (for custom convex-hull/BSP compilation) or `.obj` meshes without building a custom 3D level editor from scratch.

## Related Lane 1 Research

- [picoCAD 2 (Mar 2026) and Low-Poly Fantasy 3D Asset Pipelines](./picocad-2-mar-2026-and-low-poly-fantasy-3d-asset-pipelines-2026.md)
- [MagicaVoxel 0.99.7.2, `.vox` v150 Format, and `dot_vox` 5.2.0](./magicavoxel-09972-vox-v150-format-dot-vox-520-rust-parser-and-vs-voxlap-kv6-kvx-for-roc-arcade-2026.md)
- [Tiled and LDtk 2D Level Pipelines for ROC Arcade](./tiled-and-ldtk-2d-level-pipelines-roc-arcade-2026.md)
- [Godot 4.8 (Dec 2026): Docks, Embedded 2D Editing, and Android SDK Refresh](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)
- [Lexaloffle Voxatron 0.3.5b–0.3.6 Volumetric Fantasy Console](./lexaloffle-voxatron-035b-to-036-volumetric-128x128x64-fantasy-console-120hz-room-engine-vxc-vob-png-resource-tree-and-pico-8-picotron-origin-for-roc-arcade-2026.md)

## Proposed Follow-Up Issues (`Refs #20785`, `#28437`)

- Author a starter **TrenchBroom Generic game config + `.fgd`** spec for ROC Arcade 3D rooms (documenting Valve 220 UV texture lock and `.obj` fallback).
- Evaluate a tiny **Blockbench plugin** (using its GPL-3.0 plugin exception) exporting rigged low-poly props directly into a ROC Arcade glTF/asset manifest.

## Sources

- GitHub — [`JannisX11/blockbench`](https://github.com/JannisX11/blockbench) (`v5.2.4`, GPL-3.0 with plugin/theme exception)
- GitHub — [`sdf123098/Fox-Model-Loader`](https://github.com/sdf123098/Fox-Model-Loader) (MIT Blockbench format loader)
- GitHub — [`TrenchBroom/TrenchBroom`](https://github.com/TrenchBroom/TrenchBroom) and [Releases](https://github.com/TrenchBroom/TrenchBroom/releases) (`v2026.2` and Dec 13, 2026 `2c08545`)
