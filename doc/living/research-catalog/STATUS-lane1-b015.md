# Research Library Status — Lane 1 Batch 015 (`games-and-engines`)

- **Series ID**: `research-library-lane1-b015-v1`
- **Date**: 2026-12-21
- **Tracking**: Refs #20785, #28437
- **Base Commit**: `ab582c4c1d8768dde508d5d76ac2e0b6fe13d9a9`

## Batch 015 Deliverables (7 Files, 100% File-Disjoint)

### Deep Research (`r2`)

1. `doc/living/research-catalog/software-tools/pico8-fantasy-console-architecture-clones.md` — PICO-8 `128×128` 16-color memory-mapped VM (`0x0000..0xffff`), 16.16 fixed-point determinism, 8,192-token / 32 KB limits, and lessons for ROC Arcade (`#28437`).
2. `doc/living/research-catalog/software-tools/godot4-web-wasm-android-export-pipeline.md` — Godot 4.3–4.7.2 single-threaded Web export (`variant/thread_support=false` removing `SharedArrayBuffer`/COOP/COEP blockers), Web Audio Sample-mode limits, WebGL2, ~5 MB Brotli baseline, and ongoing lack of official C# Web export.
3. `doc/living/research-catalog/topics-concepts/mister-fpga-openfpga-arcade-hardware-preservation.md` — MiSTer FPGA (DE10-Nano Cyclone V + SDRAM) vs. Analogue Pocket `openFPGA` (49K + 15K LEs), `.rbf`/`.mra` MAME ROM pairing, BRAM/timing-closure discipline (`Arcade-Psikyo_MiSTer`), and 5th-gen N64/Saturn ceilings.

### Newly Queued Starter Drafts (`r1`)

4. `doc/living/research-catalog/software-tools/picotron-fantasy-workstation-architecture.md` — Lexaloffle's Picotron `480×270` 64-color fantasy workstation and multi-process model.
5. `doc/living/research-catalog/software-tools/macroquad-ggez-miniquad-rust-wasm-2d.md` — `macroquad`/`miniquad` zero-boilerplate Rust 2D Wasm32 & Android engine and Roc host potential.
6. `doc/living/research-catalog/topics-concepts/crt-shaders-integer-scaling-pixel-art-webgpu.md` — Integer scaling, sharp-bilinear, and mobile-friendly CRT WGSL/GLSL shaders.

### Tracker

7. `doc/living/research-catalog/STATUS-lane1-b015.md` — This batch status tracker.

## Next Queue Candidates (Lane 1 Batch 016+)

- Promote `picotron-fantasy-workstation-architecture.md`, `macroquad-ggez-miniquad-rust-wasm-2d.md`, and `crt-shaders-integer-scaling-pixel-art-webgpu.md` from `r1` → `r2`.
- Deep-dive classic arcade sound chips (YM2151/YM2610/QSound/Paula) synthesis & WebAudio Worklet emulation for `#28437`.
