# raylib 6.2 CPU/GPU Parity & Modular Build Strip for ROC Arcade (Starter Draft)

- **Slug**: `raylib-62-cpu-gpu-parity-and-modular-build-for-roc-arcade-starter`
- **Category**: ROC Arcade Host Architecture & Headless Testing
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [raylib 6.2 (Oct 15, 2026): CPU `Image` / GPU `Texture` API Parity, Modular `config.h` & GPU Skinning](./raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md)
  - [raylib 6.0 Platform Memory & Headless Golden-Frame Testing](./raylib-60-platform-memory-headless-golden-frame-testing.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Working Hypothesis

Using raylib `6.2`'s parameter-aligned CPU `Image` API for headless CI golden-frame verification—paired with `config.h` CLI flags stripping `rmodels` and unused file formats—gives ROC Arcade (`#28437`) a single minimal C99 host for both deterministic CI checks and GPU play.

## Open Questions & Prototype Plan

1. Measure stripped Wasm and Linux static binary sizes for raylib `6.2` with 3D/model/unused-codec flags disabled via `-DSUPPORT_*=0`.
2. Verify pixel-diff tolerances between raylib `6.2` CPU `Image` draws and GPU `Texture` draws on a sample ROC Arcade tilemap scene.
