# Research Library Status — Lane 1 (`games-and-engines`), Batch 050

- **Batch ID**: `research-library-lane1-b050-v1`
- **Date**: `2026-12-23`
- **Base Commit**: `61f4d2c7b92ef4d7ca23e330214c6a145e3cb3b9`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Scope**: Console/Arcade Emulation (Xenia Canary, `ares`), Modern 2D WebGL Engines (Phaser v4 Beam), and ROC Arcade Catalog

## Completed in Batch 050

| Artifact                                                                                                                                                                                                                                                                               | Tier           | Topic                                                                                                                                              |
| :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------- | :------------------------------------------------------------------------------------------------------------------------------------------------- |
| [`xenia-canary-2025-2026-xbox-360-vulkan-d3d12-shader-accuracy-apu-pacing-and-netplay-v6-2026.md`](./games-and-engines/xenia-canary-2025-2026-xbox-360-vulkan-d3d12-shader-accuracy-apu-pacing-and-netplay-v6-2026.md)                                                                 | `r2` (New)     | Xenia Canary (`2025`–`Dec 2026`) & Netplay `v6.0.0`: Xbox 360 Vulkan/D3D12 accuracy, `16000/3 us` APU pacing, 300+ title Netplay                   |
| [`phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md`](./games-and-engines/phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md) | `r2` (New)     | Phaser `v4.0.0` "Caladan" → `v4.2.1` "Giedi": Phaser Beam `RenderNode`/`DrawingContext`, unified Filters (`Blocky`, `ImageLight`), Tauri packaging |
| [`ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md`](./games-and-engines/ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md)                                 | `r2` (Refresh) | `ares` `v144`–`v148` & Sep 2026 Nightly: SDL3 migration, default CHD, C++20, N64 `paraLLEl-RDP` reset fix, Windows ARM64                           |
| [`starter-xenia-canary-gpu-accuracy-and-netplay-v6-session-patterns-for-roc-arcade-2026.md`](./games-and-engines/starter-xenia-canary-gpu-accuracy-and-netplay-v6-session-patterns-for-roc-arcade-2026.md)                                                                             | `r1`           | Starter: Xenia Canary GPU accuracy & Netplay `v6` session patterns for ROC Arcade                                                                  |
| [`starter-phaser-v421-beam-rendernodes-and-blocky-crt-filters-for-roc-arcade-2026.md`](./games-and-engines/starter-phaser-v421-beam-rendernodes-and-blocky-crt-filters-for-roc-arcade-2026.md)                                                                                         | `r1`           | Starter: Phaser `v4.2.1` Beam RenderNodes & `Blocky`/CRT filters for ROC Arcade                                                                    |
| [`starter-ares-v148-sdl3-chd-and-accuracy-first-preservation-lessons-for-roc-arcade-2026.md`](./games-and-engines/starter-ares-v148-sdl3-chd-and-accuracy-first-preservation-lessons-for-roc-arcade-2026.md)                                                                           | `r1`           | Starter: `ares` `v148` SDL3, CHD & accuracy-first preservation lessons                                                                             |

## Audit & Hygiene

- File-disjoint additive batch (7 new files, 0 modifications to existing files; 2 new deep dives + 1 refresh + 3 bidirectional starters + status).
- Cross-linked to RPCS3, shadPS4, Flycast, PCSX2, MAME, Excalibur.js, Defold, and prior `ares` catalog entries.
- `git diff --cached --check` clean; `git apply --check` clean against `61f4d2c7b92ef4d7ca23e330214c6a145e3cb3b9`.

## Queued for Next Batch (`lane1-b051`)

1. **GB Studio (`4.x`, `2025`–`2026`)**: Visual Game Boy / GBC cartridge authoring toolchain, GBVM bytecode VM, and browser/hardware `.gb` export lessons for ROC Arcade.
2. **MonoGame (`3.8.2`–`3.8.4`, `2025`–`2026`) & FNA**: C#/.NET cross-platform arcade/indie game runtime, Vulkan/SDL3 modernization, and console porting pipelines.
3. **Cemu (`2.x`, `2025`–`2026`)**: Open-source Wii U PowerPC/GX2 Vulkan emulator, Linux/macOS/Android ports, and shader-cache precompilation UX.
