# Bitsy 3D, Borksy, Bipsi/Binksi, Môsi, and Goxel 0.15.1: Micro-Engine Forks, Voxel Authoring, and Nix Asset Pipelines for ROC Arcade (`#28437`)

- **Lane:** Research Library Lane 1 — Games & Engines (`#20785`, `#28437`)
- **Batch:** `research-library-lane1-b230-v1`
- **Snapshot date:** 2027-01-01
- **Scope:** How the Bitsy ecosystem's fork/patching tools (`Bitsy 3D`, `Bitsy Color 3D`, `Borksy` / `bitsy-hacks`, `Bipsi` / `Binksi`, `Môsi`) and the open-source voxel editor `Goxel` (`0.15.1`) handle extensibility, single-file HTML packaging, licensing, and cross-platform builds — with direct design lessons for **ROC Arcade**, **id**, and Nix-reproducible asset pipelines.

## Ecosystem Comparison Matrix

| Tool / Engine                                                                                     | Latest State Verified                                                     | License                              | Primary Format / Runtime                                                                          | Key Strength                                                                              | Main Trade-Off                                                                 |
| ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- | ------------------------------------ | ------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| [Bitsy 3D (`aloelazoe/bitsy-3d`)](https://github.com/aloelazoe/bitsy-3d)                          | `v1.8.4-beta` (merges Bitsy 7.3)                                          | MIT                                  | Stacked 2D rooms in JSON; single-file HTML export                                                 | Spatial 3D transforms (boxes, wedges, billboards, planes) without losing Bitsy simplicity | Older Bitsy 7.3 base; exits not editable in 3D scene view                      |
| [Bitsy Color 3D](https://aurysystem.github.io/bitsy-forks/bitsy-color-3d/index.html)              | Active community fork                                                     | MIT-derived (verify per build)       | Stacked 2D rooms + expanded color                                                                 | Removes 3-color room ceiling for 3D dioramas                                              | Limited compatibility with upstream Bitsy 8.x hacks                            |
| [Borksy](https://ayolland.itch.io/borksy) & [`bitsy-hacks`](https://github.com/seleb/bitsy-hacks) | Tested against Bitsy `8.13` (Nov 2026)                                    | Open source (`@bitsy/hecks`)         | Post-export JS `<script>` injection into `.html`                                                  | GUI patching without a web server or manual copy-paste                                    | Fragile across Bitsy versions and forks; Bitsy 3D size breaks Borksy templates |
| [Bipsi](https://github.com/Ragzouken/bipsi) / [Binksi](https://smwhr.github.io/binksi/)           | Bipsi stable (~5 yrs); Binksi `0.14.1` (Dec 22, 2026)                     | Open source                          | Browser-based single-bundle export; Ink narrative engine in Binksi                                | Clean break from fragile monkey-patching; native Ink integration in Binksi                | Separate data format from vanilla Bitsy                                        |
| [Môsi (`zenzoa/mosi`)](https://github.com/zenzoa/mosi)                                            | GitHub archived Dec 17, 2026; moved to `codeberg.org/sgthebee/mosi`       | Open source                          | Preact + `chroma.js` browser editor                                                               | Built-in audio, larger palettes, extended scripting                                       | Repository migration creates stale links in older awesome-lists                |
| [Goxel (`guillaumechereau/goxel`)](https://github.com/guillaumechereau/goxel)                     | Desktop `0.15.1` (GitHub active in 2026 with `.glb` export & `flake.nix`) | GPL-3.0 or commercial (CLA required) | C99/C++ native + Android/iOS; exports `.glb`, `.obj`, `.ply`, `.png`, MagicaVoxel `.vox`, Qubicle | Unlimited scene size & undo, layers, marching cubes, ray tracing, Nix flake               | GNU-extension C99 blocks MSVC; CLA required for dual-licensed mobile builds    |

## Bitsy Fork & Patching Architecture

### 1. Stacked-Room 3D (`Bitsy 3D` & `Bitsy Color 3D`)

- [`aloelazoe/bitsy-3d`](https://github.com/aloelazoe/bitsy-3d) (companion page on [itch.io](https://aloelazoe.itch.io/bitsy-3d)) forks `le-doux/bitsy` under MIT and layers a **3D room-stacking model** onto 2D Bitsy rooms: placing geometry on top of another cell creates a new room layer in the same stack, rendered with orthographic or perspective cameras, fog, translucent materials, and primitives (`boxes`, `wedges`, `billboards`, `planes`).
- Game data is serialized as **JSON** (stricter punctuation rules than vanilla Bitsy's plain-text format), and exits/endings still require dropping back into the vanilla 2D room panel via Alt/Option-click selection.
- **ROC Arcade lesson:** Supporting _optional_ 2.5D/3D layer stacking over a canonical 2D tile map is a far smaller schema jump than building a full freeform scene graph — provided exits and collisions share the same typed layer coordinate.

### 2. Post-Export Monkey-Patching (`Borksy` & `seleb/bitsy-hacks`)

- Vanilla Bitsy's single-file `.html` export allows post-export modification by injecting `<script>` blocks from [`seleb/bitsy-hacks`](https://github.com/seleb/bitsy-hacks) (`@bitsy/hecks`, tested against Bitsy `8.13` in November 2026). [Borksy](https://ayolland.itch.io/borksy) wraps that workflow into a client-side GUI so authors avoid manual HTML surgery.
- **Failure mode (verified):** Because hacks patch internal Bitsy globals/functions, **upstream updates routinely break older hacks**, and forks like `Bitsy 3D` exceed Borksy's template expectations (where authors instead fall back to `bitsy-savior`).
- **ROC Arcade lesson:** Never make runtime monkey-patching of exported HTML bundles the official extension mechanism. Define a small, versioned declarative capability/manifest ABI so extensions degrade cleanly or fail fast at load time.

### 3. Clean-Room Clones (`Bipsi`, `Binksi`, `Môsi`)

- [`Ragzouken/bipsi`](https://github.com/Ragzouken/bipsi) reimplements the Bitsy authoring loop from scratch with cleaner scripting. Its active downstream fork **[Binksi](https://smwhr.github.io/binksi/)** (`0.14.1`, updated December 22, 2026) embeds **Ink** for branching dialogue and supports importing both Binksi and Bipsi projects plus exporting playable bundles and tile graphics.
- **[Môsi](https://github.com/zenzoa/mosi)** (built on Preact and `chroma.js`) adds built-in audio, larger palettes, and extended scripting. Notably, the GitHub repo was **archived on December 17, 2026** and development moved to `codeberg.org/sgthebee/mosi`.
- **ROC Arcade lesson:** Pairing a minimal 2D world editor with a proven narrative VM (like Ink) avoids inventing an ad-hoc dialog scripting language inside the tile editor — echoing our earlier Ink / Yarn Spinner research.

## Goxel `0.15.1` Deep Dive: Open-Source Voxel Authoring

- **Architecture & build:** [Goxel](https://github.com/guillaumechereau/goxel) ([download page](https://goxel.xyz/download/)) is written in **C++ (51.3%) and C (48.2%)** using GNU C99 extensions (does not compile with MSVC; uses `scons` / `mingw-w64` on Windows and `libglfw3-dev` + `libgtk-3-dev` on Linux/BSD). Crucially for our stack, the repo includes a **`flake.nix`** added for reproducible Nix builds and a recent commit adding **binary `.glb` glTF export** (via `cgltf`).
- **Core capabilities:** 24-bit RGB colors, unlimited scene size, unlimited undo buffer, layers, marching cubes rendering, procedural rendering, built-in ray tracing, and export to `.obj`, `.ply`, `.png`, **MagicaVoxel `.vox`**, Qubicle, and `.glb`.
- **Licensing & CLA trade-off:** Goxel is **GPL-3.0** with a commercial licensing option enabled by a mandatory Contributor License Agreement (CLA) — primarily so the author can ship non-GPL mobile builds on iOS and Android. For **ROC Arcade**, Goxel works cleanly as an **external, Nix-packaged authoring tool** producing MIT-safe `.vox` or `.glb` assets, while embedding its GPL-3.0 source directly into proprietary/MIT runtime crates would cross the copyleft boundary.
- **Comparison with MagicaVoxel:** Unlike closed-source MagicaVoxel (`0.99.7.2`, `.vox` v150), Goxel offers open-source transparency, unlimited scene bounds, native Linux/Android/iOS builds, and reproducible `flake.nix` packaging.

## Related Lane 1 Research

- [Bitsy 8.x, microStudio, and LowRes NX (2025–2026)](./bitsy-8x-microstudio-and-lowres-nx-2025-2026-browser-first-fantasy-consoles-tile-sprite-basic-microscript-single-file-html-and-vs-pico-8-tic-80-decker-for-roc-arcade-2026.md)
- [MagicaVoxel 0.99.7.2, `.vox` v150 Format, and `dot_vox` 5.2.0](./magicavoxel-09972-vox-v150-format-dot-vox-520-rust-parser-and-vs-voxlap-kv6-kvx-for-roc-arcade-2026.md)
- [picoCAD 2 (Mar 2026) and Low-Poly Fantasy 3D Asset Pipelines](./picocad-2-mar-2026-and-low-poly-fantasy-3d-asset-pipelines-2026.md)
- [Lexaloffle Voxatron 0.3.5b–0.3.6 Volumetric Fantasy Console](./lexaloffle-voxatron-035b-to-036-volumetric-128x128x64-fantasy-console-120hz-room-engine-vxc-vob-png-resource-tree-and-pico-8-picotron-origin-for-roc-arcade-2026.md)
- [Decker 1.71 (2025–2026) MIT HyperCard Fantasy Platform](./decker-171-2025-2026-mit-hypercard-fantasy-platform-lil-language-lilt-cli-love-deck-html-cartridges-and-dirty-rect-lessons-for-roc-arcade-and-id-2026.md)

## Proposed Follow-Up Issues (`Refs #20785`, `#28437`)

- Prototype a Nix flake input wrapping `guillaumechereau/goxel` (pinned commit with `.glb` export) for headless/desktop ROC Arcade voxel asset authoring with an export check into `dot_vox`-compatible `.vox` v150 and `.glb`.
- Document a versioned capability/extension schema for ROC Arcade micro-games so authors never rely on `Borksy`-style post-export HTML `<script>` monkey-patching.
- Track `Binksi`'s Ink + micro-world integration pattern as a reference for lightweight narrative arcade cartridges.

## Sources

- GitHub — [`guillaumechereau/goxel`](https://github.com/guillaumechereau/goxel) (v0.15.1, `flake.nix`, `.glb` export)
- Goxel — [Download Page](https://goxel.xyz/download/)
- GitHub — [`aloelazoe/bitsy-3d`](https://github.com/aloelazoe/bitsy-3d) (`v1.8.4-beta`)
- itch.io — [bitsy 3d beta by aloelazoe](https://aloelazoe.itch.io/bitsy-3d)
- GitHub — [`seleb/bitsy-hacks`](https://github.com/seleb/bitsy-hacks) (`@bitsy/hecks`, Bitsy `8.13`)
- itch.io — [Borksy Game Hacker](https://ayolland.itch.io/borksy)
- GitHub — [`Ragzouken/bipsi`](https://github.com/Ragzouken/bipsi)
- Binksi — [smwhr.github.io/binksi](https://smwhr.github.io/binksi/) (`0.14.1`, 2026-12-22)
- GitHub — [`zenzoa/mosi`](https://github.com/zenzoa/mosi) (archived Dec 17, 2026 → Codeberg)
- GitHub — [`fingoltin/awesome-bitsy`](https://github.com/fingoltin/awesome-bitsy/blob/main/README.md)
