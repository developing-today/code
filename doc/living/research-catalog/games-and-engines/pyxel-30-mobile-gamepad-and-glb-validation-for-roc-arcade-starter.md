# Pyxel 3.0 Mobile Virtual Gamepad & GLB Validation for ROC Arcade (Starter Draft)

- **Slug**: `pyxel-30-mobile-gamepad-and-glb-validation-for-roc-arcade-starter`
- **Category**: ROC Arcade Mobile Touch UX & Asset Validation
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Pyxel 3.0–Late 2026 Refresh](./pyxel-30-to-late-2026-pyodide-314-cube-3d-glb-validation-and-wasm-wheels-2026-refresh.md)
  - [Pyxel 3.0 Headless Mode, `app2html` & Cube 3D Lessons for ROC Arcade Starter](./pyxel-30-headless-mode-app2html-and-cube-3d-lessons-for-roc-arcade-starter.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Working Hypothesis

Porting Pyxel `3.0+`'s mobile virtual-gamepad diagonal/short-tap touch model, PCM encoder-delay trimming, and strict asset-schema validation into the ROC Arcade web shell directly improves mobile playability and eliminates silent malformed-cartridge crashes.

## Open Questions & Prototype Plan

1. Benchmark touch-to-frame latency of a virtual D-pad with diagonal dead-zone tuning on Android Chrome and iOS Safari.
2. Add PCM encoder-delay/padding stripping to the ROC Arcade audio asset packer so looping BGM has zero seam clicks.
