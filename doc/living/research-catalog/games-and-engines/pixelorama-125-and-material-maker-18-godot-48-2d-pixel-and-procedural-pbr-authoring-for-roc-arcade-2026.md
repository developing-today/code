# Pixelorama `v1.2.5` and Material Maker `1.8`: Godot 4.8-Based 2D Sprite and Procedural PBR Authoring for ROC Arcade (`#28437`)

- **Lane:** Research Library Lane 1 — Games & Engines (`#20785`, `#28437`)
- **Batch:** `research-library-lane1-b232-v1`
- **Snapshot date:** 2027-01-01
- **Scope:** Two open-source creative tools built on **Godot Engine** — [`Orama-Interactive/Pixelorama`](https://github.com/orama-interactive/pixelorama) (`v1.2.5-stable`, Dec 22, 2026) for sprites/tiles/animations and [`RodZill4/material-maker`](https://github.com/RodZill4/material-maker) (`1.8` / `1.9` cycle) for node-graph procedural PBR textures and 3D model painting — plus a brief year-end version check on **Defold `1.14.2` / `1.14.4-alpha`**.

## Comparison Matrix

| Tool                                                                                           | Latest Verified State                                                                                     | Engine / Base                              | License     | Platforms / Headless                                                   | Key Strength for ROC Arcade                                                        |
| ---------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------ | ----------- | ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| [Pixelorama (`Orama-Interactive/Pixelorama`)](https://github.com/orama-interactive/pixelorama) | **`v1.2.5-stable`** (Dec 22, 2026; [releases](https://github.com/Orama-Interactive/Pixelorama/releases))  | **Godot 4.8** (GDScript; no Mono required) | **MIT**     | Windows, Linux (Flathub), macOS, **Web** (GitHub Pages / itch.io)      | Open-source sprite, tile, and animation editor with browser build and localization |
| [Material Maker (`RodZill4/material-maker`)](https://github.com/RodZill4/material-maker)       | **`v1.8`** (late 2026; `1.9` PRs active; [releases](https://github.com/RodZill4/material-maker/releases)) | **Godot Engine** (`GraphEdit` node graph)  | Open source | Desktop + **CLI export**; Android (`#1565`) and iOS (`#1561`) PRs open | Procedural PBR texture authoring, 3D model painting, headless CLI baking           |

## 1. Pixelorama `v1.2.5-stable`: MIT Pixel Art & Tileset Authoring on Godot 4.8

- **Architecture & engine pinning:** [Pixelorama](https://github.com/orama-interactive/pixelorama) explicitly targets **Godot 4.8** (older Godot versions are unsupported) and is written primarily in **GDScript**, so the Mono/.NET Godot build is unnecessary.
- **Cadence & distribution:** Following `v1.2.4` (Nov 3, 2026; [CHANGELOG](https://github.com/Orama-Interactive/Pixelorama/blob/master/CHANGELOG.md)), **`v1.2.5-stable`** shipped on **Dec 22, 2026**. Stable builds distribute via GitHub Releases, Steam, itch.io, Flathub, WinGet (`winget install pixelorama`), and a **Web build** on GitHub Pages.
- **Why it matters for ROC Arcade:** MIT licensing avoids GPL copyleft questions if ROC Arcade ever forks, embeds, or packages custom sprite/tileset export presets alongside Godot 4.8 tools. Its browser build also mirrors our Web-first creator ergonomics.

## 2. Material Maker `1.8` (`1.9` Cycle): Procedural PBR & Headless CLI Baking

- **Architecture:** [Material Maker](https://github.com/RodZill4/material-maker) builds a node-based procedural texture and 3D brush painting environment directly on Godot's `GraphEdit` control.
- **2026 pipeline improvements** ([releases](https://github.com/RodZill4/material-maker/releases) & [open PRs](https://github.com/RodZill4/material-maker/pulls)):
  - **CLI export polish:** Added automatic output directory creation in command-line mode, `$resolution` filepath variable for 2D preview/export naming, and updated CLI export config for the 2026 showreel.
  - **Graph & UI polish:** Single-window mode, diagonal circuit/metro graph connections, `G`-key node grabbing, deferred `GradientEdit` color picker, SDF FBM fixes, and SVG icons.
  - **Mobile PRs in flight:** Active community PRs for **Initial Android Support (`#1565`)** and **Initial iOS Support (`#1561`)**, plus a Windows installer (`#1634`) and double-export bug fix (`#1644`, `1.9` milestone).
- **Why it matters for ROC Arcade:** Procedural `.ptex` texture graphs are tiny, diffable JSON files — far friendlier to Git/Nix reproducibility than multi-megabyte baked PNG atlases, especially when Material Maker's **CLI export** bakes target resolutions deterministically inside CI.

## 3. Quick Year-End Cross-Check: Defold `1.14.2` Stable / `1.14.4-alpha`

- Per [`defold/defold` releases](https://github.com/defold/defold/releases), Defold closed 2026 on **`v1.14.2` stable** (Dec 11, 2026, `6e41e89`, shipping `bob.jar` 222 MB + `defoldsdk.zip` 393 MB + `gdc_arm64_linux-linux`), **`v1.14.3-beta`** (Dec 29, 2026), and **`v1.14.4-alpha`** (Dec 31, 2026, `b0b33cb`).

## Related Lane 1 Research

- [Godot 4.8 (Dec 2026): Docks, Embedded 2D Editing, and Android SDK Refresh](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)
- [Godot 4.8 Embedded 2D Editing and Allocation-Free Physics for ROC Arcade Tools](./godot-48-embedded-2d-editing-and-allocation-free-physics-for-roc-arcade-tools.md)
- [Tiled and LDtk 2D Level Pipelines for ROC Arcade](./tiled-and-ldtk-2d-level-pipelines-roc-arcade-2026.md)
- [picoCAD 2 (Mar 2026) and Low-Poly Fantasy 3D Asset Pipelines](./picocad-2-mar-2026-and-low-poly-fantasy-3d-asset-pipelines-2026.md)
- [LÖVE 12 (Dec 2026) macOS 12 / SDL3 and Defold FMOD/Wasm pthread Refresh](./love-12-dec-2026-macos-12-sdl3-and-defold-fmod-wasm-pthread-refresh-2026.md)

## Proposed Follow-Up Issues (`Refs #20785`, `#28437`)

- Test **Material Maker CLI** deterministic baking of `.ptex` procedural textures to PNG atlases at parameterized `$resolution` inside a Nix derivation for ROC Arcade 3D cartridges.
- Verify **Pixelorama `v1.2.5-stable`** Godot 4.8 project export presets (spritesheet JSON + palette extraction) against our Tiled/LDtk 2D level pipeline.

## Sources

- GitHub — [`Orama-Interactive/Pixelorama`](https://github.com/orama-interactive/pixelorama), [Releases (`v1.2.5-stable`)](https://github.com/Orama-Interactive/Pixelorama/releases), and [`CHANGELOG.md`](https://github.com/Orama-Interactive/Pixelorama/blob/master/CHANGELOG.md)
- GitHub — [`RodZill4/material-maker`](https://github.com/RodZill4/material-maker), [Releases](https://github.com/RodZill4/material-maker/releases), and [Pull Requests](https://github.com/RodZill4/material-maker/pulls)
- GitHub — [`defold/defold`](https://github.com/defold/defold) and [Releases (`v1.14.2`–`v1.14.4-alpha`)](https://github.com/defold/defold/releases)
