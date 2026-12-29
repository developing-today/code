---
lane: "games-and-engines"
batch: "lane1-b062"
date: "2026-12-24"
base_commit: "fa19394d838a3905a9ea8e2014c0ef0a254987df"
refs:
  - "#20785"
  - "#28437"
---

# Research Library Status — Lane 1 (`games-and-engines`), Batch `lane1-b062`

## Completed in `lane1-b062`

- **New `r2` Deep Articles (2)**:
  - [`picocad-2-mar-2026-and-low-poly-fantasy-3d-asset-pipelines-2026.md`](./games-and-engines/picocad-2-mar-2026-and-low-poly-fantasy-3d-asset-pipelines-2026.md) — picoCAD 2 (Mar 2026, `v2.1.0`) Love2D rewrite, 192×192 UI, per-pixel depth sorting, built-in 128×128 16-color texture/animation/shading editors, and GLTF/OBJ/GIF/sprite-sheet pipelines.
  - [`firefly-zero-zig-sdk-and-multi-language-wasm-cartridge-abi-2026.md`](./games-and-engines/firefly-zero-zig-sdk-and-multi-language-wasm-cartridge-abi-2026.md) — `firefly-runtime` / `firefly-hal` 3-layer stack, `firefly-rust` & `firefly-zig` (Dec 2026) SDKs, `firefly.toml` manifest (`16384` B stack default, SHA-256 `[files]`, `cheats`), Wasm fuel limits, `set_seed` RNG, and `cpu`/`memory floor` telemetry.
- **Refreshed `r2` Article (1)**:
  - [`bevy-018-to-019-2026-bsn-scenes-webgpu-and-ecs-relations-refresh-2026.md`](./games-and-engines/bevy-018-to-019-2026-bsn-scenes-webgpu-and-ecs-relations-refresh-2026.md) — Full 2026 Bevy `0.18` (Jan) -> `0.19` (Jun) -> `0.20` (Oct) arc: `bsn!` scenes, ~20x GPU clustering, mesh shaders, system panic catching, UASTC/ASTC WebGPU texture compression (`#24223`), native `EditableText`/`Lazy Menu`/App Settings, and Bevy Metrics (6M crates.io downloads).
- **New `r1` Starter Drafts (3)**:
  - [`picocad-2-gltf-and-spritesheet-pipeline-for-roc-arcade-starter.md`](./games-and-engines/picocad-2-gltf-and-spritesheet-pipeline-for-roc-arcade-starter.md)
  - [`firefly-zero-zig-sdk-and-wasm-cartridge-host-abi-for-roc-arcade-starter.md`](./games-and-engines/firefly-zero-zig-sdk-and-wasm-cartridge-host-abi-for-roc-arcade-starter.md)
  - [`bevy-019-bsn-and-ecs-relations-vs-roc-arcade-host-starter.md`](./games-and-engines/bevy-019-bsn-and-ecs-relations-vs-roc-arcade-host-starter.md)

## Queued for Next Batches (`lane1-b063+`)

1. `love2d-12-and-sokol-webgpu-2d-retro-host-architecture-2026` — LÖVE 12 & Sokol WebGPU rendering backends for lightweight retro/fantasy toolchains.
2. `mister-fpga-and-mars-fpga-2026-open-arcade-core-status-and-crt-pipelines` — Cycle-accurate FPGA arcade preservation cores, HDMI/analog CRT scaling, and latency benchmarks.
3. `macroquad-vs-ggez-vs-tetra-2026-minimal-rust-2d-arcade-hosts` — Minimal Rust 2D frameworks compared against Bevy `0.20` and Ebitengine `v2.10` for sub-second iteration.
4. `defold-110-and-solar2d-2026-wasm-html5-arcade-bundle-size-benchmarks` — Lightweight cross-platform 2D engines and Wasm bundle budgets for browser-based arcade distribution.
