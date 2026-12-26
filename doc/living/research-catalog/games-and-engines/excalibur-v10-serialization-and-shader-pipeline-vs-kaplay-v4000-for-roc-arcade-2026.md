# Excalibur `v1.0` Serialization & Shader Pipeline vs. KAPLAY `v4000` for ROC Arcade

- **Slug**: `excalibur-v10-serialization-and-shader-pipeline-vs-kaplay-v4000-for-roc-arcade-2026`
- **Category**: `games-and-engines`
- **Lane**: Lane 1 — Games & Engines
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Excalibur.js `v0.30`–`v1.0.1` Deep Dive](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md)
  - [KAPLAY `v3001` → `v4000.0.0-alpha.28` Deep Dive](./kaplay-v3001-to-v4000-alpha28-2025-2026-kaboom-successor-typed-scenes-systems-ik-and-webgl-2026.md)

## Executive Summary

Comparing **Excalibur.js `v1.0.0`–`v1.0.1`** (November 2026, BSD-2, zero runtime dependencies) against **KAPLAY `v3001` → `v4000.0.0-alpha.28`** (December 8, 2026, MIT) clarifies the exact design space for **ROC Arcade (`#28437`)**'s browser preview shell, cartridge SDK ergonomics, and save/rendering contracts. Excalibur `v1.0` represents mature, SemVer-stable engineering: Bevy-style plugins (`Engine.addPlugin`), an explicit multi-pass WebGL2 post-processing stack (`Framebuffer` → `ShaderPass` → `ShaderPipeline` with `ex.glsl` premultiplied-alpha adaptation), fail-loudly JSON save validation (`validateEntityData`), implicit-millisecond time units, and a codemod/lint CLI (`ex upgrade`, `ex doctor`, `ex mcp`) ([Excalibur v1.0.0 Release](https://excaliburjs.com/blog/excalibur-1-0-0-released/), [Migration Guide](https://excaliburjs.com/docs/migration/)). KAPLAY `v4000` optimizes for minimal-boilerplate arcade authoring: functional component composition (`add([pos(), sprite(), area(), body()])`), compile-time `strictScenes` transitions, explicit `SystemPhase.AfterFixedUpdate` hooks, build-time atlas fast paths (`repack: false`), `fakeMouse()` gamepad UI unification, and an on-canvas blue crash screen—at the cost of prolonged `v4000` alpha churn ([KAPLAY Blog](https://kaplayjs.com/blog/), [`kaplay/CHANGELOG.md`](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md)). Neither replaces Roc/Rust as the deterministic simulation core for ROC Arcade, but combining KAPLAY's cartridge authoring ergonomics with Excalibur `v1.0`'s validation, shader pipeline, and CI discipline yields a clean blueprint for our 298-game catalog.

## Architecture & Subsystem Comparison

| Dimension                   | Excalibur.js `v1.0.0`–`v1.0.1` (Nov 2026)                                                                                | KAPLAY `v4000.0.0-alpha.28` (Dec 2026)                                                                            | Best Pattern to Borrow for ROC Arcade                                                                     |
| :-------------------------- | :----------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------- |
| License & Stability         | BSD-2, zero runtime deps, **SemVer `v1.0`** (ESM-only)                                                                   | MIT, rapid **`v4000` alpha** churn (`alpha.22`→`alpha.28`)                                                        | Pin SemVer-stable contracts for the ROC Arcade cartridge ABI                                              |
| Composition Model           | ECS + Bevy-inspired `Engine.addPlugin(...)`                                                                              | Functional component arrays (`add([...])`) + `system()` / `SystemPhase`                                           | KAPLAY's compact cartridge ergonomics + explicit `FixedUpdate` phases                                     |
| Multi-Pass Shaders          | Public `ex.Framebuffer` → `ex.ShaderPass` → `ex.ShaderPipeline` + `ex.glsl` premultiplied-alpha helper                   | WebGL 2D custom shaders with multi-texture uniforms, blend modes, `Picture` batch cache                           | Excalibur's explicit multi-pass pipeline & premultiplied-alpha guardrails for CRT/bloom                   |
| 2D Lighting                 | Opt-in `LightingSystem` (Canvas2D rasterized & uploaded per frame)                                                       | Custom WebGL shaders / blend modes (no Canvas2D upload path)                                                      | Avoid per-frame Canvas2D-to-GPU uploads on mobile WebViews; use WebGL2 passes                             |
| Serialization & Saves       | `ex.Serializer` + `registerCustomSerializer` + fail-loudly `validateEntityData` (`v1.0.1` fixed `null`/`NaN`/`Infinity`) | Manual JSON / browser storage (no built-in entity validator)                                                      | Excalibur's **fail-loudly schema validation** on every cartridge save/snapshot                            |
| Scene & Input Safety        | `Scene.pause()`/`resume()`, `Actor.canPause`, implicit-ms time units                                                     | `kaplayTypes` `strictScenes: true`, `fakeMouse()` gamepad cursor, blue crash screen                               | Combine `strictScenes` compile-time checks, `fakeMouse()`, implicit-ms units, and on-canvas error overlay |
| Built-In Gameplay & Physics | Sleeping Realistic Physics bodies, distance-sorted tile contacts, SpriteFusion/Tiled/LDtk                                | `isSensor` broadphase culling, `RuleSystem`/`DecisionTree`/`StateMachine`, FABRIK/CCD IK, `repack: false` atlases | Build-time atlas `repack: false`, `isSensor` culling, and distance-sorted tile seam fixes                 |
| Tooling & CI                | `ex upgrade`, `ex doctor`, `ex docs`, `ex mcp`, PR-gated `excalibur-benchmark`                                           | KAPLAYground Monaco web IDE, Colyseus guide                                                                       | PR-gated frame-time benchmarks + `doctor` static cartridge linter                                         |

## Mechanics, Failure Modes & Performance Trade-Offs

1. **Multi-Pass Post-Processing vs. Mobile Bandwidth**:
   - Excalibur's `Framebuffer` + `ShaderPass` + `ShaderPipeline` with per-pass downsampling/upsampling enables clean retro CRT, scanline, and bloom effects while `ex.glsl` prevents dark premultiplied-alpha sprite fringes. However, its opt-in 2D `LightingSystem` rasterizes a 2D Canvas and uploads it to the GPU every frame—a known bandwidth trap on high-DPR Android WebViews ([Excalibur v1.0.0 Release](https://excaliburjs.com/blog/excalibur-1-0-0-released/)).
   - KAPLAY's `Picture` API (caching static draw batches) and `repack: false` (`#1063`) eliminate runtime atlas repacking stalls during cartridge boot, while `AreaCompOpt.isSensor` prevents decorative entities from polluting collision broadphases ([`kaplay/CHANGELOG.md`](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md)).
2. **Fail-Loudly Serialization Edge Cases**:
   - Even with Excalibur `v1.0.0`'s dedicated serializer, `v1.0.1` had to ship immediately to patch `null`, `NaN`, and `Infinity` serialization edge cases ([Excalibur GitHub Releases](https://github.com/excaliburjs/excalibur/releases)). This confirms that ROC Arcade save envelopes must reject non-finite floats and schema mismatches loudly at load time rather than silently corrupting gameplay state.
3. **JS GC & Determinism Limits**:
   - Both Excalibur and KAPLAY run on JS/V8/JSC with IEEE-754 floating-point math and garbage collection. Neither provides bit-exact cross-architecture determinism for rollback netcode or deterministic replay verification; for ROC Arcade, core simulation ticks belong in pure Roc/Rust (compiled to Wasm/native), using JS/WebGL2 strictly as the presentation shell.
4. **Open Benchmark Protocol (Android WebView 60 Hz)**:
   - Neither project has published an independent head-to-head Android WebView benchmark comparing Excalibur `v1.0.1` vs. KAPLAY `v4000-alpha.28` bundle size and 60 Hz frame pacing (Excalibur's own `v1.0.0` post left comparative charts as `"TODO ERIK IS TIRED, HE WILL PUT CHART HERE"`). Before adopting either for a browser-side shell, run a standardized 500-sprite + 1-bloom-pass + 200-collider trace on mid-range Android WebView measuring cold bundle `.gz` size, p95/p99 frame time (budget `<= 16.67 ms`), and GC pause frequency.

## Cross-Platform, Wasm & Android Implications

- **Web & Discord Activities**: Both engines run directly in browsers without a Wasm runtime download, making KAPLAY (MIT) ideal for rapid web/Discord Activity game-jam spikes and Excalibur `v1.0` (BSD-2) strong for longer-lived TypeScript 2D web games.
- **Android (`id` Mobile / Capacitor)**: Packaging JS engines for Android via WebView/Capacitor inherits WebView GC pauses and high-DPR fill-rate constraints; ROC Arcade's primary Android runtime should stay native/Rust-hosted (with `16 KB` ELF alignment), reserving JS/WebGL2 engines strictly for browser preview/prototyping.

## Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **ROC Arcade (`#28437`) Cartridge SDK & Preview Shell**:
  - Adopt Excalibur `v1.0`'s **fail-loudly save schema validator** (rejecting `NaN`/`Infinity`/version drift), **implicit-millisecond time convention**, and **`Framebuffer` -> `ShaderPass` -> `ShaderPipeline`** CRT/bloom abstraction.
  - Adopt KAPLAY `v4000`'s **`strictScenes` compile-time transition typing**, **`fakeMouse()`** gamepad-to-UI cursor, **`repack: false`** build-time atlas contract, and **on-canvas crash overlay**.
  - Mirror `excalibur-benchmark` and `ex doctor` in our CI (`Fleet`) to catch 60 Hz frame regressions and unattached/invalid cartridge entities on every PR.
- **`Launchpad` & `id`**: Use KAPLAY `v4000` (pinned to an exact alpha tag) or Excalibur `v1.0.1` only for throwaway web/Discord Activity spikes when testing a mechanic before implementing the canonical pure-Roc cartridge.
- **`Super`**: Excalibur's `ex mcp` CLI pattern (exposing docs search and `doctor` diagnostics over MCP) is a clean template for exposing ROC Arcade cartridge lint/build tools to `Super` coding agents.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**:
  - Excalibur.js reached `v1.0.0` (Nov 8–11, 2026) and `v1.0.1` under BSD-2 with zero runtime deps, ESM-only output, SemVer stability, `Engine.addPlugin`, `Framebuffer`/`ShaderPass`/`ShaderPipeline`/`ex.glsl`, Canvas2D-uploaded opt-in 2D lighting, `ex.Serializer` + `validateEntityData` (`v1.0.1` fixed `null`/`NaN`/`Infinity`), and `ex upgrade`/`ex doctor`/`ex mcp` ([Excalibur v1.0.0 Release](https://excaliburjs.com/blog/excalibur-1-0-0-released/), [Releases](https://github.com/excaliburjs/excalibur/releases), [Migration Guide](https://excaliburjs.com/docs/migration/)).
  - KAPLAY reached `4000.0.0-alpha.28` (Dec 8, 2026) under MIT with `strictScenes`, `system()`/`SystemPhase`, `Picture` draw-batch caching, `repack: false` (`#1063`), `isSensor` broadphase culling, `RuleSystem`/`DecisionTree`/`StateMachine`, FABRIK/CCD IK, `fakeMouse()`, and an on-canvas crash screen ([`kaplay/CHANGELOG.md`](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md), [KAPLAY Blog](https://kaplayjs.com/blog/)).
- **Unverified / Pending Benchmarks**:
  - Exact Realistic Physics sleeping speedups in Excalibur `v1.0.0` and head-to-head Android WebView 60 Hz frame pacing vs. KAPLAY `v4000` remain unmeasured pending local benchmark runs.
- **Speculation**:
  - When KAPLAY `v4000` exits alpha to a stable SemVer release is unannounced; any prototyping usage must pin exact npm alpha versions.

## Primary Citations

- [Excalibur v1.0.0 Released! (Nov 11, 2026)](https://excaliburjs.com/blog/excalibur-1-0-0-released/)
- [Excalibur.js GitHub Releases (`v1.0.0`–`v1.0.1`)](https://github.com/excaliburjs/excalibur/releases)
- [Excalibur.js `v0.x` → `v1.0.0` Migration Guide](https://excaliburjs.com/docs/migration/)
- [`kaplayjs/kaplay` `CHANGELOG.md` (`v4000-alpha.25`–`alpha.28`)](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md)
- [KAPLAY Official Blog (`v4000` Alpha Series, Dec 8, 2026)](https://kaplayjs.com/blog/)
