# GB Studio (`4.2.0`–`4.3.2`, `2025`–`2026`): GBVM Bytecode, `music.gbstudio.dev` MIDI Tracker, Plugin Manager & Constrained Cartridge Authoring

- **Category**: `games-and-engines`
- **Lane**: `research-library-lane1` (`lane1-b051`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [PICO-8 `0.2.6`–`0.2.7` & Untrusted Cart Security](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)
  - [TIC-80 & Playdate Constrained Arcade Contracts](./tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026.md)
  - [WASM-4 & Firefly Zero 64 KB WebAssembly Fantasy Consoles](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
  - [Starter: GB Studio `4.3.2` GBVM Constraints & Web Music Tracker Patterns for ROC Arcade](./starter-gb-studio-432-gbvm-constraints-and-web-music-tracker-patterns-for-roc-arcade-2026.md)

## 1. Executive Summary

[GB Studio](https://github.com/chrismaltby/gb-studio/releases) by Chris Maltby is an open-source visual + bytecode game authoring suite targeting real Game Boy, Game Boy Color, Analogue Pocket (`.pocket`), and HTML5 web ROM builds. After more than a year of development since `4.1.3` (Sep 2024), **`4.2.0`** shipped on February 13, 2026 as the largest release in the project's history (180+ changes, improvements, and bug fixes), followed by **`4.3.0`–`4.3.2`** in June 2026 integrating the standalone web music editor (`music.gbstudio.dev`) with MIDI input, world-view notes, and expanded plugin preview hooks ([GB Studio Devlog](https://chrismaltby.itch.io/gb-studio/devlog)).

## 2. Architecture: Visual Graph → GBVM Bytecode → Real Hardware ROM

- **GBVM (Game Boy Virtual Machine)**: Rather than interpreting high-level visual scripts directly in C at runtime, GB Studio compiles scene/actor event graphs into compact stack-based **GBVM bytecode** (including VRAM tile-swapping operations like `VM_REPLACE_TILE` used by tileset plugins, per [GB Studio 4.2 Plugin Manager notes](https://note.com/yousu_ga_okashii/n/nfecad42e6e94?hl=en)) linked against a C/GBDK-2020 runtime.
- **Standalone Web Audio Tooling (`4.3.0`, Jun 2026)**: Chris Maltby extracted and upgraded the music tracker as a standalone browser app (`music.gbstudio.dev`, announced April 21, 2026) and folded it directly into GB Studio `4.3.0` (June 8, 2026) with live **MIDI input**, followed by `4.3.1`–`4.3.2` (June 11–22, 2026) fixing music-file deletion crashes, pattern-deletion during preview, and multi-select script-event deletion ([GB Studio Devlog](https://chrismaltby.itch.io/gb-studio/devlog)).
- **Plugin Ecosystem**: `4.2`–`4.3` broadened plugin-author preview hooks and Plugin Manager workflows so community creators can ship custom event blocks and VRAM/tile extensions without forking the core engine.

## 3. Release Timeline (`4.1.x` → `4.3.2`)

| Version             | Date            | Verified Highlights ([Devlog](https://chrismaltby.itch.io/gb-studio/devlog), [GitHub Releases](https://github.com/chrismaltby/gb-studio/releases)) |
| :------------------ | :-------------- | :------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`4.1.0`–`4.1.3`** | Sep 2024        | Project-file format upgrade; fixed large-project build freezes, GBVM script-calling bugs, and missing build error reporting.                       |
| **`4.2.0`–`4.2.2`** | Feb 13–24, 2026 | 180+ changes/improvements/fixes; `4.2.2` resolved off-screen actors briefly flickering on scene load and post-upgrade build failures.              |
| **`4.3.0`–`4.3.2`** | Jun 8–22, 2026  | Integrated `music.gbstudio.dev` music editor with MIDI input, world-view notes, expanded plugin previews, and music/event editor stability fixes.  |

## 4. Failure Modes & Design Trade-Offs

- **Hardware Ceiling as a Design Forcing Function**: Strict Game Boy VRAM tile budgets, sprite-per-scanline limits, and bank-switching force clean asset budgeting—making games automatically portable to low-end web/mobile emulators—but constrain modern physics or high-entity-count arcade genres.
- **Large-Project Build Sensitivity**: As seen in `4.1.2` and `4.2.2`, visual-graph-to-C-to-ROM pipelines can suffer build freezes or subtle scene-load initialization races (off-screen actor flashes) unless incremental compilation and deterministic scene-entry tests are enforced.

## 5. Concrete Relevance to ROC Arcade Catalog (`#28437`)

- **Browser-First Companion Asset Tools**: Decoupling a chiptune/music tracker (`music.gbstudio.dev`) as a zero-install web tool with MIDI support that shares the exact native project format is a great blueprint for ROC Arcade's browser authoring utilities.
- **Bytecode / IR Split**: Compiling high-level authoring graphs into a tiny, inspectable bytecode (GBVM) or pure Roc state machine keeps runtime determinism airtight across desktop, browser Wasm, and Android hosts.
