# CRT Shaders, Integer Scaling & Pixel-Art Presentation on WebGL2/WebGPU

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Scope & Why It Matters

Rendering low-resolution arcade and fantasy-console framebuffers (`128×128`, `160×160`, `240p`) on modern high-DPI OLED/LCD displays without shimmering pixels or smeared bilinear blur requires **integer scaling**, **pixel-art-aware anti-aliasing** (sharp bilinear / Pixellate), or multi-pass **CRT phosphor/scanline shaders** (`slang-shaders`, CRT-Geom, CRT-Royale). Designing a lightweight, mobile-battery-friendly WebGL2/WebGPU presentation pass bridges the visual gap between [MiSTer FPGA](../topics-concepts/mister-fpga-openfpga-arcade-hardware-preservation.md) analog output and browser/Android arcade runners.

## Research Questions for `r2` Promotion

1. **Non-Integer Aspect Ratio Correction**: Compare strict integer scaling (letterboxed) vs. sharp-bilinear subpixel interpolation for 4:3 arcade resolutions on 16:9/20:9 mobile screens.
2. **Mobile GPU Cost of CRT Passes**: Benchmark single-pass scanline/aperture-grille WGSL/GLSL shaders vs. multi-pass bloom/halation on mid-range Android GPUs.
3. **Accessibility & High-Contrast Toggle**: Ensure CRT curvature/scanlines can be cleanly disabled for readability ([UX Mobile & Accessibility](../crosscutting/ux-mobile-accessibility.md)).

## Related Catalog Entries

- [MiSTer FPGA & Analogue Pocket `openFPGA`](../topics-concepts/mister-fpga-openfpga-arcade-hardware-preservation.md)
- [Godot 4 Web/Wasm32 & Android Export Pipelines](../software-tools/godot4-web-wasm-android-export-pipeline.md)
- [UX Mobile & Accessibility](../crosscutting/ux-mobile-accessibility.md)

## Initial Sources

- [MiSTer-devel/Arcade-Psikyo_MiSTer — CRT & Rotation Scaling Reference (GitHub)](https://github.com/MiSTer-devel/Arcade-Psikyo_MiSTer)
