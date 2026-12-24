# Research Library Status — Lane 1 (`games-and-engines`), Batch 049

- **Batch ID**: `research-library-lane1-b049-v1`
- **Date**: `2026-12-23`
- **Base Commit**: `14acdbc2ba7128a511fe17490f1c4567fe58bd35`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Scope**: Games, Engines, Fantasy Consoles & ROC Arcade Catalog (`doc/roc-arcade-program/`)

## Completed in Batch 049

| Artifact                                                                                                                                                                                                                                                                                   | Tier | Topic                                                                                                                                 |
| :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--- | :------------------------------------------------------------------------------------------------------------------------------------ |
| [`littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md`](./games-and-engines/littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md)           | `r2` | LittleJS `2025`–`2026`: zero-dependency 2D/3D HTML5 engine, 29 KB/72 KB Vite tree-shaken bundles, swept arcade physics                |
| [`pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md`](./games-and-engines/pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md) | `r2` | PICO-8 `0.2.6`–`0.2.7`: `z8lua` preprocessor removal, untrusted-cart security patch, `rrect`/P8SCII outlines, Splore offline prefetch |
| [`renpy-84-to-862-2025-2026-python-312-web-live2d-automated-testing-traceback-autosave-and-android-16-hardening-2026.md`](./games-and-engines/renpy-84-to-862-2025-2026-python-312-web-live2d-automated-testing-traceback-autosave-and-android-16-hardening-2026.md)                       | `r2` | Ren'Py `8.4`–`8.6.2`: Python 3.12 consolidation, Web Live2D, Automated Testing, traceback auto-save, Android 16 hardening             |
| [`starter-littlejs-29kb-tree-shaken-html5-arcade-cartridges-for-roc-arcade-2026.md`](./games-and-engines/starter-littlejs-29kb-tree-shaken-html5-arcade-cartridges-for-roc-arcade-2026.md)                                                                                                 | `r1` | Starter: LittleJS 29 KB tree-shaken HTML5 arcade cartridges for ROC Arcade                                                            |
| [`starter-pico-8-splore-cache-prefetching-and-untrusted-cartridge-sandboxing-for-roc-arcade-2026.md`](./games-and-engines/starter-pico-8-splore-cache-prefetching-and-untrusted-cartridge-sandboxing-for-roc-arcade-2026.md)                                                               | `r1` | Starter: PICO-8 Splore cache prefetching & untrusted cartridge sandboxing                                                             |
| [`starter-renpy-deterministic-rollback-traceback-autosave-and-automated-narrative-testing-2026.md`](./games-and-engines/starter-renpy-deterministic-rollback-traceback-autosave-and-automated-narrative-testing-2026.md)                                                                   | `r1` | Starter: Ren'Py deterministic rollback, traceback auto-save & automated narrative testing                                             |

## Audit & Hygiene

- File-disjoint additive batch (7 new files, 0 modifications to existing files).
- Bidirectional `r2` <-> `r1` links and cross-links to Excalibur.js, Defold, Macroquad, Picotron, TIC-80/Playdate, WASM-4, ScummVM, and Godot 4.5–4.7 verified.
- `git diff --cached --check` clean; `git apply --check` clean against `14acdbc2ba7128a511fe17490f1c4567fe58bd35`.

## Queued for Next Batch (`lane1-b050`)

1. **Xenia Canary (`2025`–`2026`)**: Xbox 360 PowerPC-to-x86/ARM64 JIT & Vulkan/D3D12 shader translation architecture and preservation lessons.
2. **Phaser `v4.0` / Beam Renderer (`2025`–`2026`)**: TypeScript/WebGL2 2D web game engine architecture vs. Excalibur `v1.0` and LittleJS.
3. **Ebitengine (`v2.8`–`v2.9`, `2025`–`2026`)**: Go 2D game engine (Kage shader language, Wasm/Android/iOS/Nintendo Switch backends) and comparison vs. Macroquad/Roc hosts.
