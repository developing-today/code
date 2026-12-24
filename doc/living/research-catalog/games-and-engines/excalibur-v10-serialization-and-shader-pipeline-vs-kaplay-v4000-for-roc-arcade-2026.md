# Starter Synthesis: Excalibur `v1.0` Serialization & Shader Pipeline vs. KAPLAY `v4000` for ROC Arcade

- **Slug**: `excalibur-v10-serialization-and-shader-pipeline-vs-kaplay-v4000-for-roc-arcade-2026`
- **Category**: `games-and-engines`
- **Lane**: Lane 1 — Games & Engines
- **Status**: `r1` (starter synthesis)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Excalibur.js `v0.30`–`v1.0.1` Deep Dive](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md)
  - [KAPLAY `v3001` → `v4000.0.0-alpha.28` Deep Dive](./kaplay-v3001-to-v4000-alpha28-2025-2026-kaboom-successor-typed-scenes-systems-ik-and-webgl-2026.md)

## Key Takeaways

- **Excalibur `v1.0.0`** (Nov 2026, BSD-2, zero runtime deps) prioritizes long-term SemVer stability, Bevy-style plugins, explicit `Framebuffer` → `ShaderPass` → `ShaderPipeline` post-processing, fail-loudly JSON save validation (`validateEntityData`), and CLI codemods (`ex upgrade`, `ex doctor`, `ex mcp`).
- **KAPLAY `v4000`** optimizes for rapid arcade prototyping with functional component composition, strict typed scenes, and lightweight `system()` phases.
- **ROC Arcade Takeaway**: For our browser/web ROC Arcade preview shell and cartridge SDK ergonomics, pair KAPLAY's minimal cartridge surface with Excalibur `v1.0`'s **fail-loudly save schema validator**, **implicit-millisecond time convention**, and **PR-gated benchmark + doctor lint CLI**.

## Open Gaps

- Benchmark Excalibur `v1.0.1` vs. KAPLAY `v4000` bundle size and 60 Hz frame pacing on mid-range Android WebView.
