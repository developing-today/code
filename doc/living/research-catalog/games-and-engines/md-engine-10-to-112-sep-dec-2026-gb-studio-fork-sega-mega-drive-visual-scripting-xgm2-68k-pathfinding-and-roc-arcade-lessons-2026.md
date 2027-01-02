# MD Engine 1.0–1.1.2 (Sep–Dec 2026): GB Studio-Based Visual Scripting for Real Sega Mega Drive / Genesis ROMs and Multi-Target Export

- **Date:** 2027-01-01
- **Lane:** Research Library Lane 1 — Games & Engines (`research-library-lane1-b242-v1`)
- **Tracking:** Refs #20785 (ROC Arcade Catalog `#28437`)
- **Scope:** Architecture, release evolution (`0.1.4` → `1.1.2`, Sep–Dec 17, 2026), 16-bit Mega Drive hardware pipeline, multi-platform export, and ROC Arcade authoring lessons from **MD Engine** by Two Black Cats.

## 1. Overview & Release Timeline

**MD Engine** (developed and published by Two Black Cats, released on Steam on September 7, 2026 for Windows, macOS, and Linux at \$19.99) is a visual-scripting retro game authoring environment whose editor UI and event-graph workflow are based on Chris Maltby's open-source **GB Studio** (`4.2.0` lineage) ([MD Engine on Steam](https://store.steampowered.com/app/3706620/MD_Engine/), [MD Engine Docs](https://mdengine.dev/docs/)). Unlike fantasy consoles that target a virtual machine, MD Engine compiles projects into genuine **Sega Mega Drive / Genesis** ROMs tested on original Mega Drive 1 (JP NTSC), Mega Drive 2 (PAL), Genesis 1–3 (NTSC), RetroN 3 HD, and Analogue Mega Sg hardware, while also exporting wrapped builds for **Web (HTML5), Windows (including Steam Achievements), Linux, macOS, Android, iOS, and Linux Handhelds** ([MD Engine on Steam](https://store.steampowered.com/app/3706620/MD_Engine/), [SuperIndie announcement](https://superindie.games/new-releases/f/two-black-cats-brings-mega-drive-development-to-everyone)).

### Verified Late-2026 Release Cadence

- **Pre-release `0.1.4`** ([Steam pre-release notes](https://store.steampowered.com/news/app/3706620/view/496098500727013932?l=dutch&snr=1_5_9_)):
  - Synced editor UX with GB Studio `4.2.0` and added Scene Notes (collapsible Markdown with linked entities), Scene Minimap, and global Script Search (`Ctrl+Shift+F`).
  - Added **68K ASM hot-path BFS and A\* pathfinding** (8-directional, configurable grid), **Collision Grid** acceleration for shmups and large maps, 16×16 terrain slopes, EFIGS multi-language text rendering, non-fatal warnings for unmapped/invalid memory access, and an integrated **serial cartridge flasher** (MID/DID chip identification, ROM header parsing, SRAM backup/restore, one-click "Flash Last Export", and **AMD Unlock Bypass** claiming ~5.5× faster flash writes).
- **`1.0.9` / `1.1.0` (Oct 13, 2026)** ([Steam Community](https://steamcommunity.com/app/3706620)):
  - Compiler performance tweaks, new pathfinding events, selectable default Sprite Engine plus a **Shared Sprite Engine**, native **palette cycling**, **line-scroll waves**, and **raster gradients**, 8-direction Tile Movement, variable-indexed animations, experimental **30 FPS mode**, palette previews without opening Mini Painter, and XGM2 safeguard preventing crashes when invoking Play Music without a prior Load event.
- **`1.1.1` (Oct 26, 2026)** ([Steam Community](https://steamcommunity.com/app/3706620)): XGM2 audio timing refinements and music-play edge-case fixes.
- **`1.1.2` (Dec 17, 2026)** ([MD Engine on Steam](https://store.steampowered.com/app/3706620/MD_Engine/)): Mini Painter performance optimizations for large images and actor local-variable bug fixes.

## 2. Architecture, Trade-Offs & Failure Modes

- **GB Studio UX + 16-bit Mega Drive runtime:** Forking GB Studio's visual event-graph editor lets creators skip writing Motorola 68000 C/ASM (as required in raw SGDK) while preserving real-hardware constraints — palettes, tile/sprite VRAM limits, XGM2 sound driver rules, and raster effects. It also includes a **16:9 widescreen mode** and an in-editor **real-time debugger** inspecting palettes, variables, actor coordinates, and event logic ([MD Engine Docs](https://mdengine.dev/docs/), [MD Engine on Steam](https://store.steampowered.com/app/3706620/MD_Engine/)).
- **Verified facts vs. vendor claims:** The Steam store page and changelogs confirm real-hardware testing across Mega Drive 1/2, Genesis 1–3, and Mega Sg, as well as the `0.1.4`–`1.1.2` feature set; the "~5.5× faster flash writes" AMD Unlock Bypass figure and "no coding required" ergonomics are vendor-stated claims not independently benchmarked here.
- **Audio & framerate pitfalls:** The `1.1.0`–`1.1.1` XGM2 timing and load-before-play fixes highlight a classic Mega Drive constraint: Z80-driven XGM2 playback is sensitive to 68K bus contention and uninitialized track handles. Similarly, the experimental 30 FPS mode trades authentic 60 Hz arcade feel for extra per-frame CPU headroom on heavy scenes.
- **Commercial closed-wrapper boundary:** Although the editor UI builds on MIT-licensed GB Studio, MD Engine itself is distributed as a commercial Steam tool (\$19.99), making it a design reference rather than an open-source dependency for `developing-today/code`.

## 3. Concrete Relevance to ROC Arcade (`#28437`)

1. **Dual-target cartridge contract (Real ROM + Wrapped Web/Mobile):** MD Engine validates a practical authoring pattern for ROC Arcade — authoring against strict, authentic hardware budgets (palettes, sprite pools, raster effects, sound driver state) while offering one-click export to HTML5 Web, desktop, Android, iOS, and handhelds.
2. **Hot-path escape hatches inside visual/high-level runtimes:** Putting BFS/A\* pathfinding and spatial collision grids in optimized native/68K hot paths while keeping gameplay logic declarative mirrors how a Roc host platform should expose deterministic spatial queries and pathfinding primitives to pure Roc game modules.
3. **In-editor live inspection & safety diagnostics:** Non-fatal unmapped-memory warnings, live palette/variable/actor inspection, and "guardrail defaults" (like refusing to crash when audio `Play` runs before `Load`) are high-leverage DX patterns to adopt in ROC Arcade's host harness.

## 4. Related Research Catalog Notes

- [gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md](gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md)
- [gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026.md](gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026.md)
- [sgdk-211-xgm2-rescomp-and-240p-test-suite-mdfourier-calibration-contracts-for-roc-arcade-2026.md](sgdk-211-xgm2-rescomp-and-240p-test-suite-mdfourier-calibration-contracts-for-roc-arcade-2026.md)
- [snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md](snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md)
