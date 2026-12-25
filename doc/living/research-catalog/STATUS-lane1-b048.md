# Research Library Lane 1 — Batch 048 Status (`lane1-b048`)

- **Series ID**: `research-library-lane1-b048-v1`
- **Lane**: Lane 1 — Games & Engines
- **Date**: 2026-12-23
- **Base SHA**: `75151d8a404cea699fc1a8d7b8b8ecb850dd62f3`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Next Lane 1 Batch**: `lane1-b049` (queued: LittleJS ultra-lightweight 2D WebGL2 engine, Xenia Canary Xbox 360 / XBLA preservation, PICO-8 `0.2.6`–`0.2.7` cartridge & token-limit contract, Ren'Py `8.x` / visual novel VM preservation)

## Batch 048 Deliverables (7 Files, 100% File-Disjoint)

### `r2` Deep Dives (3)

1. [Excalibur.js (`v0.30`–`v1.0.1`, 2025–Nov 2026): TypeScript 2D Lighting, Multi-Pass Shader Pipelines, Fail-Loudly Serialization & CLI Codemods](./games-and-engines/excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md)
2. [Macroquad (`0.4.14`–`0.4.16`) & Miniquad (`0.4.11`, 2025–2026): Minimalist Rust/Wasm/Android Host Architecture & Soundness Trade-Offs](./games-and-engines/macroquad-0416-and-miniquad-0411-2025-2026-minimalist-rust-wasm-android-host-and-soundness-tradeoffs-2026.md)
3. [ScummVM (`2.9.1` → `2026.1.0`–`2026.4.0` CalVer, 2025–Oct 2026): `MetaEngine` Plugins, `OSystem` HAL & Deterministic `Event Recorder`](./games-and-engines/scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md)

### `r1` Starter Syntheses (3, Bidirectionally Cross-Linked)

1. [Excalibur `v1.0` Serialization & Shader Pipeline vs. KAPLAY `v4000` for ROC Arcade](./games-and-engines/excalibur-v10-serialization-and-shader-pipeline-vs-kaplay-v4000-for-roc-arcade-2026.md)
2. [Miniquad Thin Wasm Bridge vs. `wgpu` & Sokol for ROC Arcade Host](./games-and-engines/miniquad-thin-wasm-bridge-vs-wgpu-and-sokol-for-roc-arcade-host-2026.md)
3. [ScummVM `MetaEngine` Detection & `Event Recorder` Patterns for ROC Arcade Catalog](./games-and-engines/scummvm-metaengine-detection-and-event-recorder-patterns-for-roc-arcade-catalog-2026.md)

## Static Audit Checklist

- [x] Verified zero catalog overlap against `origin/main` (`75151d8a404cea699fc1a8d7b8b8ecb850dd62f3`) — pivoted away from PCSX2, Dolphin, and MAME after confirming existing coverage in `games-and-engines/`
- [x] All relative Markdown links verified on disk against `origin/main` + batch files
- [x] `git diff --cached --check` clean (no whitespace or conflict-marker issues)
- [x] DCO `Signed-off-by` and additive `Refs #20785`, `Refs #28437` applied (no `Fixes`/`Closes`)
