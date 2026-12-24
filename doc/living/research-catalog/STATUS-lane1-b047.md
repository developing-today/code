# Research Library Lane 1 — Batch 047 Status (`lane1-b047`)

- **Series ID**: `research-library-lane1-b047-v1`
- **Lane**: Lane 1 — Games & Engines
- **Date**: 2026-12-23
- **Base SHA**: `d5635f5b80ebb4be08c2678982469feb2932b6c2`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Next Lane 1 Batch**: `lane1-b048` (queued: PCSX2 `2.x` + `paraLLEl-GS`, Dolphin `25xx`/`26xx` + RetroAchievements, Excalibur.js / LittleJS, MAME `0.28x` arcade preservation)

## Batch 047 Deliverables (7 Files, 100% File-Disjoint)

### `r2` Deep Dives (3)

1. [DuckStation (2024–Dec 2026): PlayStation 1 Multi-Arch JIT, PGXP, Runahead & the GPLv3 → CC-BY-NC-ND Licensing Split (QuackStation)](./games-and-engines/duckstation-2024-2026-psx-pgxp-multiarch-jit-runahead-and-polyform-cc-licensing-quackstation-fork-2026.md)
2. [shadPS4 (`v0.8`–`v0.21.0` & Dec 2026 Nightlies): C++ PS4 Direct x86-64 Execution, GCN/Vulkan Recompiler, `sceNet` P2P & Rosetta 2](./games-and-engines/shadps4-v08-to-v021-2025-2026-ps4-x86-direct-exec-gcn-vulkan-scenet-p2p-and-rosetta2-2026.md)
3. [KAPLAY (`v3001` → `v4000.0.0-alpha.28`, 2024–Dec 2026): Kaboom.js Successor, Strict Typed Scenes, `system()` Phases, IK & WebGL 2D Architecture](./games-and-engines/kaplay-v3001-to-v4000-alpha28-2025-2026-kaboom-successor-typed-scenes-systems-ik-and-webgl-2026.md)

### `r1` Starter Syntheses (3, Bidirectionally Cross-Linked)

1. [DuckStation PGXP & Runahead vs. QuackStation FOSS Packaging for ROC Arcade](./games-and-engines/duckstation-pgxp-and-runahead-vs-quackstation-foss-packaging-for-roc-arcade-2026.md)
2. [shadPS4 Core/Launcher Split, `.zar` Archives & Shader Recompiler Lessons for ROC Arcade](./games-and-engines/shadps4-core-launcher-split-zar-archives-and-shader-recompiler-lessons-for-roc-arcade-2026.md)
3. [KAPLAY `v4000` Component Ergonomics & Strict Scenes vs. ROC Arcade Cartridge API](./games-and-engines/kaplay-v4000-component-ergonomics-and-strict-scenes-vs-roc-arcade-cartridge-api-2026.md)

## Static Audit Checklist

- [x] Verified zero catalog overlap against `origin/main` (`d5635f5b80ebb4be08c2678982469feb2932b6c2`)
- [x] All relative Markdown links verified on disk against `origin/main` + batch files
- [x] `git diff --cached --check` clean (no whitespace or conflict-marker issues)
- [x] DCO `Signed-off-by` and additive `Refs #20785`, `Refs #28437` applied (no `Fixes`/`Closes`)
