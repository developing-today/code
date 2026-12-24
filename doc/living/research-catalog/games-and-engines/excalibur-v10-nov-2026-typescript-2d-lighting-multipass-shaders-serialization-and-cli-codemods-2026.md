# Excalibur.js (`v0.30`–`v1.0.1`, 2025–Nov 2026): TypeScript 2D Lighting, Multi-Pass Shader Pipelines, Fail-Loudly Serialization & CLI Codemods

- **Slug**: `excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026`
- **Category**: `games-and-engines`
- **Lane**: Lane 1 — Games & Engines
- **Status**: `r2` (deep-dive complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Excalibur `v1.0` Serialization & Shader Pipeline vs. KAPLAY `v4000` for ROC Arcade](./excalibur-v10-serialization-and-shader-pipeline-vs-kaplay-v4000-for-roc-arcade-2026.md)
  - [KAPLAY `v3001` → `v4000.0.0-alpha.28`](./kaplay-v3001-to-v4000-alpha28-2025-2026-kaboom-successor-typed-scenes-systems-ik-and-webgl-2026.md)

## 1. Executive Summary & Release Timeline

After 13 years, nearly 4,000 commits, and over 120 contributors, **Excalibur.js** — a zero-runtime-dependency, BSD-2-licensed 2D TypeScript/HTML5 game engine — reached **`v1.0.0`** on November 8–11, 2026 (following `v0.30.0` in Jan/Feb 2025, `v0.31.0` on Sep 26, 2025, and `v0.32.0` on Dec 23, 2025), with a quick **`v1.0.1`** patch addressing `null`/`NaN`/`Infinity` handling in the serializer and multiline `Font`/`Text` `lineHeight` ([Excalibur v1.0.0 Release Blog](https://excaliburjs.com/blog/excalibur-1-0-0-released/), [GitHub Releases](https://github.com/excaliburjs/excalibur/releases)).

Starting at `v1.0.0`, Excalibur commits to SemVer stability, ships **ESM-only output**, standardizes all time units to implicit milliseconds (removing `Ms` suffixes and fixing `Sound`/`SoundTrack` durations that were previously in seconds), and normalizes boolean state to synchronous `isX` getters while keeping side-effecting or $O(n)$ checks as verb methods ([Migration Guide](https://excaliburjs.com/docs/migration/)).

## 2. Architecture & `v1.0.0` Subsystems

- **Bevy-Inspired Plugin API**: `Engine.addPlugin(...)` unifies registering ECS systems, custom renderers, and pre/post lifecycle hooks behind a single composable abstraction ([Release Blog](https://excaliburjs.com/blog/excalibur-1-0-0-released/)).
- **Composable Multi-Pass Materials & Post-Processors**: Built on three new public WebGL2 primitives — `ex.Framebuffer` (render destination and texture source), `ex.ShaderPass`, and `ex.ShaderPipeline` (linear chain with per-pass upsampling/downsampling for cheap glow, blur, and bloom). A new `ex.glsl` tagged template literal injects `#version 300 es` / `precision mediump float` boilerplate and automatically adapts straight-alpha fragment shaders to Excalibur's premultiplied-alpha pipeline. Materials are enumerable via `game.graphicsContext.materials` for DevTools inspection.
- **Opt-In 2D Lighting**: Supports ambient lights, point lights, cone lights, and occluders (`LightingConfig` / per-scene `LightingSystem`). Critically, the lighting overlay is **rasterized with the 2D Canvas API and re-uploaded to the GPU each frame**, which is why it is strictly opt-in rather than enabled globally.
- **Fail-Loudly Serialization API**: `ex.Serializer.init()` registers built-in components for JSON round-tripping (browser `localStorage`, disk saves, or multiplayer server sync). Custom types register via `registerCustomSerializer(name, serialize, deserialize)`, and deserialization runs `validateEntityData` before trusting input so corrupted saves fail loudly rather than half-loading.
- **Pause System & Web Audio Mixer**: First-class `Scene.pause()` / `resume()` and `Actor.canPause` / `isPaused` decouple pause menus from gameplay clocks; a rebuilt Web Audio mixer and `SoundManager` add layered and spatial audio.
- **Physics & TileMap Pipeline**: Realistic Physics bodies now sleep by default (introduced in `v0.32` and hardened in `v1.0`), contacts are sorted by distance to eliminate tile-seam artifacts, `TileMap` defaults to `compositeStrategy: 'separate'`, and the SpriteFusion plugin (alongside Tiled and LDtk) supports `tileAttributeFactory` callbacks plus non-rendered `objectLayers` for spawn/trigger data ([Excalibur Blog](https://excaliburjs.com/blog)).
- **CLI, Codemods & MCP**: The `excalibur` CLI (`ex upgrade`, `ex doctor`, `ex docs`, `ex mcp`) automates `v0.x` → `v1.0` codemods, runs type-aware lint checks (e.g., catching unadded actors), searches docs offline, and exposes basic MCP commands over CLI tooling ([create-excalibur Releases](https://github.com/excaliburjs/create-excalibur/releases)).

## 3. Performance, Failure Modes & Trade-Offs

- **Verified Gains vs. Unverified Claims**: `v1.0.0` introduced PR-gated `excalibur-benchmark` regression tracking and significant Realistic Physics body-sleeping speedups, though the release post itself notes comparative charts were still pending publication ("TODO ERIK IS TIRED, HE WILL PUT CHART HERE") — treat exact speedup ratios as unverified until benchmark numbers are published ([Release Blog](https://excaliburjs.com/blog/excalibur-1-0-0-released/)).
- **Failure Modes**:
  1. **Canvas-to-GPU Upload Overhead in 2D Lighting**: Re-uploading a Canvas2D lighting overlay every frame can bottleneck mobile WebGL2 bandwidth at high DPR.
  2. **Premultiplied-Alpha Shader Footguns**: Hand-written shaders bypassing `ex.glsl` can exhibit dark fringes around sprite edges.
  3. **Serializer Edge Cases**: `v1.0.1` immediately had to patch `null`/`NaN`/`Infinity` serialization bugs, underscoring why strict schema validation (`validateEntityData`) is mandatory for untrusted or cross-version saves.
  4. **Browser/JS GC & Determinism**: Runs on JS/V8/JSC with IEEE-754 floating-point physics; unsuitable for bit-exact cross-arch rollback netcode without an external fixed-point simulation core.

## 4. Cross-Platform, Wasm & Android Implications

Excalibur targets browsers natively (WebGL2 + Web Audio) and packages for Android/iOS via Capacitor or desktop via Electron/Tauri for Steam and Itch.io commercial releases. Unlike Rust/Wasm engines, it requires zero Wasm toolchain or binary download overhead beyond its ESM bundle, but inherits WebView memory/GC constraints on low-end Android devices.

## 5. Concrete Relevance to Our Projects (`ROC Arcade`, `id`, `Super`, `Launchpad`)

- **Fail-Loudly Save Validation**: Adopting Excalibur's `validateEntityData` contract for ROC Arcade cartridge save/snapshot envelopes prevents silent half-loaded state corruption.
- **Shader Ergonomics**: The `Framebuffer` + `ShaderPass` + `ShaderPipeline` trio and premultiplied-alpha guardrails are a clean reference for ROC Arcade CRT/bloom post-processing stacks.
- **PR-Gated Benchmarks & Doctor Lints**: Mirroring `excalibur-benchmark` and `ex doctor` in our `id` / ROC Arcade CI catches frame-time regressions and common cartridge API mistakes early.

## 6. Primary Citations

- [Excalibur v1.0.0 Released! (Nov 11, 2026)](https://excaliburjs.com/blog/excalibur-1-0-0-released/)
- [Excalibur.js GitHub Releases (`v1.0.0`–`v1.0.1`)](https://github.com/excaliburjs/excalibur/releases)
- [Excalibur.js v0.x → v1.0.0 Migration Guide](https://excaliburjs.com/docs/migration/)
- [Excalibur.js Official Blog (SpriteFusion & Events)](https://excaliburjs.com/blog)
- [`excaliburjs/create-excalibur` CLI Releases](https://github.com/excaliburjs/create-excalibur/releases)
