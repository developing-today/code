# MagicaVoxel `0.99.7.2`, `.vox` v150 RIFF Format (`fmt/976`), & `dot_vox 5.2.0` (Rust): Chunk Spec, `MATL`/`nTRN` Scene Graph, Licensing Boundaries, & Interchange vs. Voxlap `.kv6`/`.kvx` for ROC Arcade

- **Lane**: Research Library Lane 1 — Games & Engines (`#20785`, `#28437`)
- **Primary Upstreams**: [MagicaVoxel `0.99.7.2`](https://ephtracy.github.io/) ([`mv_main.html`](https://github.com/ephtracy/ephtracy.github.io/blob/master/mv_main.html)), [`.vox` Core Spec](https://github.com/ephtracy/voxel-model/blob/master/MagicaVoxel-file-format-vox.txt) & [Extension Spec](https://github.com/ephtracy/voxel-model/blob/master/MagicaVoxel-file-format-vox-extension.txt), [PRONOM `fmt/976`](https://pronom.nationalarchives.gov.uk/fmt/976), & [`dust-engine/dot_vox` `v5.2.0`](https://github.com/dust-engine/dot_vox) ([crates.io](https://crates.io/crates/dot_vox))
- **Direct Companion**: Extends Lane 1 `b228` [`voxlap-roxlap-betterspades-and-openspades-pure-voxel-retro-engines-vxl-kv6-kvx-kfa-3d-dda-brickmap-and-roc-arcade-lessons-2026.md`](./voxlap-roxlap-betterspades-and-openspades-pure-voxel-retro-engines-vxl-kv6-kvx-kfa-3d-dda-brickmap-and-roc-arcade-lessons-2026.md) by comparing modern `.vox` authoring/interchange against classic `.vxl`/`.kv6`/`.kvx`.
- **Status**: Living research note (producer-complete, statically audited).

---

## 1. Executive Summary

**MagicaVoxel** (`0.99.7.2`, Jul 12, 2025) is the dominant modern voxel authoring tool for indie games, yet its binary **`.vox` (version `150`, PRONOM `fmt/976`)** format is deliberately minimal—a RIFF-style chunk stream storing sparse `(x, y, z, colorIndex)` bytes inside a `256 × 256 × 256` grid plus a 255-color palette.

For **ROC Arcade (`#28437`)**, three practical realities govern `.vox` adoption:

1. **Simple, Tiny Rust Parsing (`dot_vox 5.2.0`, MIT, Jan 2026)**: Only **1,391 SLoC (38.7 KiB)** on crates.io, bumped to **`nom 8` and Rust edition 2024**, with `MATL` and scene-graph (`nTRN`/`nGRP`/`nSHP`) support (legacy `MATT` dropped since `3.0.0`).
2. **Hard Per-Object Limits**: Because each coordinate in an `XYZI` chunk is a single byte (`0–255`), a single model caps at **`256 × 256 × 256` voxels** and **255 usable palette colors** (slot `0` is empty space). Larger scenes rely on scene-graph instancing (`nTRN`/`nGRP`/`nSHP`).
3. **Editor Redistribution vs. Format Freedom**: MagicaVoxel itself is **Win/Mac closed-source freeware** that explicitly _forbids redistributing or bundling the software_ in other packages. Linux/CI/ROC Arcade workflows must treat `.vox` as an open interchange format—pairing **`dot_vox`** in Rust with open-source editors like **Goxel** (GPL-3.0, Linux/macOS/Windows/BSD/iOS/Android) or **Blender** (`MagicaVoxel VOX format` extension for 4.2+).

---

## 2. `.vox` v150 RIFF Chunk Specification

From [`MagicaVoxel-file-format-vox.txt`](https://github.com/ephtracy/voxel-model/blob/master/MagicaVoxel-file-format-vox.txt), [`MagicaVoxel-file-format-vox-extension.txt`](https://github.com/ephtracy/voxel-model/blob/master/MagicaVoxel-file-format-vox-extension.txt), and [Mint `.vox` Guide (Dec 2026)](https://mint.gg/guides/what-is-a-vox-file):

- **Header**: 4-byte ASCII magic `'VOX '` followed by 32-bit little-endian version `150` (`0x96`).
- **Chunk Framing**: Every chunk begins with `id[4]` + `content_bytes (i32)` + `children_bytes (i32)`. Root chunk is `MAIN`.

| Chunk ID                 | Role                            | Payload / Limit Notes                                                                                                    |
| :----------------------- | :------------------------------ | :----------------------------------------------------------------------------------------------------------------------- |
| `MAIN`                   | Root container                  | Wraps all model, palette, scene-graph, and material chunks                                                               |
| `PACK`                   | Optional model count            | Legacy (`0.98.2` animation); `i32 numModels`                                                                             |
| `SIZE`                   | Model bounds                    | `i32 size_x, size_y, size_z` (**Z is gravity/up axis**)                                                                  |
| `XYZI`                   | Sparse voxel list               | `i32 numVoxels` + `N × (u8 x, u8 y, u8 z, u8 colorIndex)` (4 bytes/voxel; caps object at `256³`)                         |
| `RGBA`                   | Optional palette                | `256 × (u8 R, u8 G, u8 B, u8 A)`; file entries `[0..254]` map to palette indices `[1..255]` (**255 usable colors**)      |
| `nTRN` / `nGRP` / `nSHP` | Scene graph (extension)         | Transform, group, and shape nodes with `DICT` attributes (`_name`, `_hidden`) placing/referencing multiple `256³` models |
| `MATL`                   | Material properties (extension) | Per-palette-color `diffuse`, `metal`, `glass`, `emissive`, roughness (replaces obsolete `MATT`)                          |
| `META`                   | Undocumented (0.99.7.2)         | Animation playback range per update log; absent from official `.txt` specs                                               |

> **Real-World Byte Density** ([Mint Dec 7, 2026 measurement](https://mint.gg/guides/what-is-a-vox-file)): A `72 × 72 × 126` `.vox` file with `150,764` filled voxels occupied `632,495` bytes—`603,056` bytes (~95%) went straight to uncompressed 4-byte `XYZI` tuples. For shipping game assets or Wasm bundles, `.vox` is ideal as an **authoring format**, not a compressed runtime delivery format (compress with Zstd/ZX0 or convert to greedy-meshed `GLB`/brickmaps at build time).

---

## 3. Format & Tooling Comparison: `.vox` vs. Voxlap `.kv6`/`.kvx`/`.vxl`

| Dimension                   | MagicaVoxel `.vox` (`v150`)                                                               | Voxlap `.kv6` / Build `.kvx`                                              | Voxlap `.vxl`                              |
| :-------------------------- | :---------------------------------------------------------------------------------------- | :------------------------------------------------------------------------ | :----------------------------------------- |
| **Primary Role**            | Modern sparse object & scene authoring                                                    | Retro voxel sprites (with pivot & face visibility)                        | Destructible volumetric terrain maps       |
| **Coordinate / Size Limit** | `256 × 256 × 256` per model; larger via `nTRN` scene graph                                | Sprite bounds; MIP-mapped at runtime (`kv6mip`)                           | Large continuous world columns (RLE spans) |
| **Palette / Material**      | 255 RGBA colors + optional `MATL` (metal/glass/emissive)                                  | Palette-indexed RGB + baked face-normal/vis masks                         | Per-voxel RGB + lighting/surface encoding  |
| **Animation Support**       | No native skeleton; multi-model/frame metadata undocumented (`META`)                      | Paired with `.kfa` limb/bone rigs                                         | Static/editable world                      |
| **Up Axis**                 | **Z-up** (requires axis swap when exporting to Y-up `glTF`/Three.js/`wgpu`)               | Engine-specific                                                           | Z-down in original Voxlap                  |
| **Rust Ecosystem**          | [`dot_vox 5.2.0`](https://crates.io/crates/dot_vox) (MIT, `nom 8`, Rust 2024, 1,391 SLoC) | [`NCrashed/roxlap`](https://github.com/NCrashed/roxlap) (clean-room Rust) | `libvxl` (MIT, C) & `roxlap`               |

---

## 4. Failure Modes & Gotchas

1. **Off-by-One Palette Indexing (`[0..254]` → `[1..255]`)**: The `RGBA` chunk stores 256 entries, but index `0` represents empty space; readers that skip shifting `palette[i + 1]` corrupt every color by one slot.
2. **Undocumented `META` & `MATT`→`MATL` Breakage**: `dot_vox >= 3.0.0` rejects legacy `MATT` chunks. New parsers must safely skip unknown RIFF chunks (like `META`) using `content_bytes + children_bytes` so future MagicaVoxel updates never break loading.
3. **Material Loss on Mesh Export**: Converting `.vox` → `OBJ`/`GLB`/`STL` preserves geometry/colors, but most exporters drop `MATL` metal/glass/emissive attributes unless explicitly mapped to PBR factors.
4. **No Units & Z-Up Convention**: `.vox` carries no physical scale unit and uses Z-up; asset compilers must apply an explicit `(x, z, -y)` or engine-canonical transform and scale factor.
5. **Licensing Boundary**: Never bundle MagicaVoxel binaries inside Nix caches, CI artifacts, or ROC Arcade SDK distributions—its license forbids third-party redistribution.

---

## 5. Sibling Research Links

- **Pure-Voxel Retro Engines (`Voxlap`, `roxlap`, `BetterSpades`, `OpenSpades`)**: [`voxlap-roxlap-betterspades-and-openspades-pure-voxel-retro-engines-vxl-kv6-kvx-kfa-3d-dda-brickmap-and-roc-arcade-lessons-2026.md`](./voxlap-roxlap-betterspades-and-openspades-pure-voxel-retro-engines-vxl-kv6-kvx-kfa-3d-dda-brickmap-and-roc-arcade-lessons-2026.md)
- **Modern Voxel Sandboxes (`Luanti`)**: [`luanti-510-to-5181-2024-2026-voxel-platform-mod-sandbox-sscsm-luma-flint-and-wasm-opfs-for-roc-arcade-2026.md`](./luanti-510-to-5181-2024-2026-voxel-platform-mod-sandbox-sscsm-luma-flint-and-wasm-opfs-for-roc-arcade-2026.md)
- **Deterministic Voxel Physics (`Rapier` `no_std`)**: [`rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md`](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
- **Low-Poly / Retro `glTF` Pipelines**: [`picocad-2-gltf-and-spritesheet-pipeline-for-roc-arcade-starter.md`](./picocad-2-gltf-and-spritesheet-pipeline-for-roc-arcade-starter.md) | [`bevy-019-bsn-headless-gltf-and-ggrs-022-for-roc-arcade-starter.md`](./bevy-019-bsn-headless-gltf-and-ggrs-022-for-roc-arcade-starter.md)

---

## 6. Actionable Lessons for ROC Arcade (`#28437`)

1. **Accept `.vox` as an Authoring Input, Compile to Packed Runtime Assets**: Support `.vox` import via MIT `dot_vox 5.2.0` in build-time asset tools (stripping unknown chunks safely and normalizing Z-up + `palette[i + 1]`), then compile to greedy-meshed `GLB` or compressed brickmaps for Wasm/runtime distribution—avoiding raw uncompressed 4-byte `XYZI` payloads in browser downloads.
2. **Use `MATL` → PBR Mapping Tables**: Preserve emissive/metal/glass palette flags explicitly during asset compilation rather than flattening `.vox` files to plain albedo colors.
3. **Keep Authoring Tooling Open in CI/Nix**: Document **Goxel** (GPL-3.0) and Blender's `.vox` extension for reproducible, Linux-native workflows without touching MagicaVoxel's non-redistributable binaries.

---

## 7. Primary Sources

- MagicaVoxel Official Page (`0.99.7.2`, Jul 12, 2025): <https://ephtracy.github.io/> | <https://github.com/ephtracy/ephtracy.github.io/blob/master/mv_main.html>
- `.vox` Core & Extension Format Specs: <https://github.com/ephtracy/voxel-model/blob/master/MagicaVoxel-file-format-vox.txt> | <https://github.com/ephtracy/voxel-model/blob/master/MagicaVoxel-file-format-vox-extension.txt>
- UK National Archives PRONOM Entry (`fmt/976`): <https://pronom.nationalarchives.gov.uk/fmt/976>
- `dust-engine/dot_vox` (`v5.2.0`, MIT): <https://github.com/dust-engine/dot_vox> | <https://crates.io/crates/dot_vox>
- Mint `.vox` File Guide & Byte Measurement (Dec 7, 2026): <https://mint.gg/guides/what-is-a-vox-file>
