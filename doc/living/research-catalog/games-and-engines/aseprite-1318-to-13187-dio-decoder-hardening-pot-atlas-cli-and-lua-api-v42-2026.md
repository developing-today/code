# Aseprite `v1.3.18`–`v1.3.18.7`: Modular `dio` Binary Decoder Hardening, Power-of-Two CLI Atlas Export, Lua API v42, and Extension Security (2026)

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r2` (Deep Dive)
- **Starter Draft**: [aseprite-1318-pixel-art-pipeline-and-binary-format-starter-2026.md](./aseprite-1318-pixel-art-pipeline-and-binary-format-starter-2026.md)
- **Related Program**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`)
- **Last Verified**: 2026-12-23

## 1. Executive Summary

Aseprite (`aseprite/aseprite`) is the de facto pixel-art, sprite-sheet, and tilemap authoring tool for 2D indie and retro arcade pipelines, distributed under a source-available EULA (commercial prebuilt binaries plus a build-from-source path) with a scriptable Lua API and headless `--batch` CLI exporter ([aseprite/aseprite Releases](https://github.com/aseprite/aseprite/releases)). Between `v1.3.18` (July 23, 2026) and `v1.3.18.7` (December 2026), Aseprite modularized its `.aseprite` encoder into the `dio` library, added a power-of-two sprite-sheet flag to both the UI and CLI, advanced its Lua scripting API to **version 42**, hardened the `.aseprite` binary decoder against malformed chunks, and patched a compressed-extension path-traversal vulnerability.

For ROC Arcade (`#28437`), these updates directly affect how sprite sheets, tilemaps, and animation metadata flow into deterministic build pipelines alongside [Tiled & LDtk 2D level pipelines](./tiled-and-ldtk-2d-level-pipelines-roc-arcade-2026.md).

## 2. Release Progression (`v1.3.18` → `v1.3.18.7`)

All changes below are verified directly from the upstream release notes ([aseprite/aseprite Releases](https://github.com/aseprite/aseprite/releases)):

| Version                       | Highlights                                                                                                                                                                                                                                                                     | Issue / PR Refs                                               |
| :---------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------ |
| **`v1.3.18`** (Jul 23, 2026)  | Moved the `.aseprite` encoder into the modular `dio` library; faster in-memory undo/redo; added **"power of two sheet size"** option to both UI and CLI; added custom format save/load extension support; added CLI extension installation; replaced `pre-commit` with `prek`. | `#5677`, `#5437`, `#5529`, `#5861`, `#5174`, `#5748`, `#5789` |
| **`v1.3.18.2`**               | Added Lua `save` and `beforesave` sprite events (advancing Lua API to v41).                                                                                                                                                                                                    | Release notes (`v1.3.18.2`)                                   |
| **`v1.3.18.3`**               | Hardened `.aseprite` binary decoder to support arbitrary tileset IDs and bounds-check chunk reads.                                                                                                                                                                             | Release notes (`v1.3.18.3`)                                   |
| **`v1.3.18.4` – `v1.3.18.6`** | Registered `.psd` support via the custom format extension mechanism (`#6007`); fixed tilemap copy/paste bugs; fixed Sprite Sheet JSON newline escaping (`#6044`) and default JSON output file handling (`#6066`).                                                              | `#6007`, `#6044`, `#6066`                                     |
| **`v1.3.18.7`** (Dec 2026)    | Advanced Lua API to **v42**; hardened `.aseprite` decoder against compressed data outside cel/tileset chunks (`#6207`) and out-of-range color chunk crashes (`#6168`); fixed **compressed extension path-traversal** vulnerability (`#6118`).                                  | `#6207`, `#6168`, `#6118`                                     |

## 3. Pipeline & Engineering Takeaways for ROC Arcade

### 3.1 Deterministic CLI Atlas & JSON Export (`--batch` + Power-of-Two)

GPU and WebGL/WebGPU texture atlases frequently require power-of-two (PoT) dimensions for mipmapping, compressed texture alignment, or hardware compatibility. The `v1.3.18` CLI and UI PoT sheet-size flag (`#5529`, `#5861`) removes the need for a post-export Python/Rust repacking pass just to pad atlases. Pairing `v1.3.18.6+` also avoids broken JSON metadata from unescaped newlines (`#6044`) and missing default JSON output paths (`#6066`).

### 3.2 Lua API v42 & Custom Format Extensions for Asset Validation

- **Save-Time Hooks (`beforesave` / `save`)**: Added in `v1.3.18.2` (with API v42 in `v1.3.18.7`), Lua scripts can now enforce palette constraints, tag naming conventions, or tile-grid alignment right when an artist saves—catching asset-contract violations before CI.
- **CLI Extension Install (`#5748`) & Custom Formats (`#5174`)**: Teams can distribute reproducible project extensions (including custom binary/JSON exporters) via CLI setup scripts, though `v1.3.18.7` should be the minimum baseline because of the compressed extension path-traversal fix (`#6118`).

### 3.3 Parsing `.aseprite` Directly vs. Exporting via CLI

Moving the `.aseprite` encoder into `dio` (`#5677`) underscores that the `.aseprite` binary format is a structured chunk container suitable for direct ingestion in Rust/Zig/Roc asset compilers—avoiding a mandatory Aseprite binary dependency in CI (important given Aseprite's source-available EULA). However, the `v1.3.18.3` and `v1.3.18.7` decoder fixes provide an exact fuzzing checklist for any custom `.aseprite` parser in `developing-today/code`:

1. Accept non-contiguous / arbitrary tileset IDs rather than assuming dense 0-based indices (`v1.3.18.3`).
2. Strictly bounds-check every chunk length against the remaining file buffer (`v1.3.18.3`).
3. Reject or safely handle unexpected compressed payloads outside cel/tileset chunks (`#6207`).
4. Validate color-chunk palette/index bounds before indexing (`#6168`).

## 4. Cross-References

- Starter overview: [aseprite-1318-pixel-art-pipeline-and-binary-format-starter-2026.md](./aseprite-1318-pixel-art-pipeline-and-binary-format-starter-2026.md)
- Related 2D asset pipeline deep dive:
  - [Tiled & LDtk 2D Level Pipelines for ROC Arcade](./tiled-and-ldtk-2d-level-pipelines-roc-arcade-2026.md)
