# Pyxel 3.0 Headless Mode, `app2html` & Cube 3D Lessons for ROC Arcade (Starter Draft)

- **Slug**: `pyxel-30-headless-mode-app2html-and-cube-3d-lessons-for-roc-arcade-starter`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter draft — queued for `r2` harness & audio prototype)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related Articles**:
  - [Pyxel 2.5–3.0.8 Rust Core, Cube 3D, Wasm SIMD128 & Headless Mode](./pyxel-25-to-308-2025-2026-rust-core-cube-3d-wasm-simd128-headless-and-mml-2026.md)
  - [Picotron 0.2–0.3 Beta Fantasy Workstation & 256K PNG Cartridges](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md)
  - [Kira Rust Expressive Game Audio & Wasm Limits](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)

## Research Questions for `r2`

1. **Frame-Driven Headless CI Runner**: Design a `headless=True` input-injection mode for ROC Arcade hosts modeled on Pyxel `3.0.8` so every catalog game runs deterministic golden-frame tests in Nix CI.
2. **Tiny Chiptune Synth (`blip_buf` + MML)**: Evaluate embedding a Rust `blip_buf` + MML synth (with seeded `gen_bgm`) inside ROC Arcade's host audio engine vs. Kira/Sokol audio.
3. **Mobile Web Virtual Gamepad**: Benchmark Pyxel Web's diagonal-aware touch gamepad and `1024`-sample Android audio buffer tuning for ROC Arcade's Wasm shell.
