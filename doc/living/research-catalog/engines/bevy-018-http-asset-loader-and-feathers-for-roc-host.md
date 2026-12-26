---
slug: bevy-018-http-asset-loader-and-feathers-for-roc-host
title: "Evaluating Bevy 0.18 (HTTP/Wasm Asset Loader & Feathers UI) as a Reference Host Shell"
category: engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - bevy-016-to-018-gpu-driven-feathers-solari-http-assets-2026.md
  - ../crosscutting/latency-ladder.md
  - ../games-and-engines/bevy-018-ecs-relationships-and-webgpu-host-for-roc-arcade.md
  - ../games-and-engines/bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md
---

# Evaluating `Bevy 0.18` (HTTP/Wasm Asset Loader & `Feathers` UI) as a Reference Host Shell

## Executive Summary

**`Bevy 0.18`** (Jan 13, 2026) offers built-in `http://`/`https://` asset streaming (`ureq` on native, `fetch` on Wasm) and early `Feathers` editor widgets, **but you should NOT build a long-lived `#28437` ROC Arcade editor or reference host directly on `0.18`'s `experimental_bevy_feathers`**. In **`Bevy 0.19` (Jun 19, 2026)**, Bevy shipped **BSN (`bsn!` macro)**, **ported `Feathers` onto BSN**, graduated `experimental_bevy_feathers` to **`bevy_feathers`** (PR `#24108`), and added `EditableText` plus an official App Settings framework—meaning any UI built on `0.18`'s pre-BSN `Feathers` faces an immediate rewrite. On the browser side, even a stripped `2D` + `http` + `Feathers` Bevy Wasm build carries a **`~2.6 MB` Brotli floor** (`9 MB` uncompressed), making it well-suited for a rich native/web debugging workbench but far heavier than thin `wgpu`, `macroquad`, or Canvas2D cartridge runners.

**Recommendation for `#28437` ROC Arcade**: **Skip `Bevy 0.18` for `Feathers` UI work and target `Bevy 0.19+` (`bevy_feathers` + `bsn!`)** for native/Wasm arcade inspector tooling and HTTP-streamed asset browsers, while keeping the 298-game instant-play web cartridge runner on a lightweight `< 250 KB` WebGL2/Canvas2D shell.

---

## Architecture: HTTP/Wasm Asset Streaming & `Feathers` + `BSN` UI

### Built-In `http://` / `https://` Asset Streaming (`0.17`–`0.18+`)

- **Dual Backend**: `Bevy`'s `AssetServer` resolves `http://` and `https://` paths natively via `ureq` on desktop/mobile and browser `fetch()` on `wasm32`, enabling a single reference host shell to load ROC Arcade cartridge manifests, sprite sheets, KTX2 textures, and audio banks directly from `Fleet` or Cloudflare R2 over HTTPS.
- **Caching & Integrity Considerations**: Because `AssetServer` streams over HTTP without built-in BLAKE3 content verification, `#28437` hosts should fetch immutable content-addressed URLs (`https://cdn.../blobs/<blake3>.ktx2`) served with `Cache-Control: public, max-age=31536000, immutable` and `CORS` headers (`Access-Control-Allow-Origin`) so browsers and native HTTP caches never serve stale assets.

### Key Question 1: Binary & Wasm Footprint (`Bevy` `2D` + `http` + `Feathers` vs. `wgpu` / `macroquad`)

| Host Shell Stack                                                                                  | Uncompressed Wasm | Brotli Transfer Size | UI / Asset Tooling Included                                                                           | Recommended Role in `#28437`                                            |
| :------------------------------------------------------------------------------------------------ | :---------------- | :------------------- | :---------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------- |
| **Bevy `0.18`–`0.19` (`2D` + `http` + `bevy_feathers` + `opt-level="z"` + LTO + `wasm-opt -Oz`)** | `~9–12 MB`        | **`~2.6–3.5 MB`**    | Full ECS, `AssetServer` HTTP/fetch, `bevy_feathers` editor widgets, `EditableText`, 8-dir gamepad nav | Native/Wasm cartridge debugger, level/palette editor & cabinet launcher |
| **Bare `wgpu` + `winit` (+ `egui` optional)**                                                     | `~2.5–4.5 MB`     | `~0.8–1.6 MB`        | Manual asset fetch; optional immediate-mode `egui`                                                    | Custom WGSL/CRT host without Bevy ECS churn                             |
| **`macroquad` (Minimal Rust 2D/GLES2/WebGL)**                                                     | `~0.5–1.5 MB`     | `~0.2–0.5 MB`        | Minimal built-in 2D/UI; single-crate zero-boilerplates                                                | Lightweight Rust 2D prototype shell (lacks WebGPU compute)              |
| **Pure HTML5 Canvas2D / WebGL2 JS Shim + Roc Wasm**                                               | `< 0.5 MB`        | **`< 0.15 MB`**      | Browser DOM for overlays; native `fetch()`                                                            | Instant-load 298-game ROC Arcade web catalog                            |

### Key Question 2: `BSN` Migration Risk & `Feathers` Post-`0.18` Stability

Tracking `Bevy 0.18` → `0.19` (Jun 19, 2026) resolves the `BSN` uncertainty directly:

1. **Graduation from Experimental (`PR #24108`)**: In `Bevy 0.19`, `experimental_bevy_feathers` was renamed to **`bevy_feathers`** and declared stable enough for broad tooling use (no longer substantially more experimental than the rest of Bevy, though still subject to Bevy's normal pre-1.0 minor-release breaks).
2. **Port to `BSN` (`bsn!` Macro)**: `Feathers` was ported to Bevy Scene Notation (`bsn!`) in `0.19` alongside new editor widgets (**text input via `EditableText`**, **number input**, **dropdown menu button**, **menu divider**) and an official **App Settings** framework (persisting graphics options, panel layouts, audio volume, and window bounds as ECS resources). Note that while `bsn!` works in Rust code in `0.19`, a first-party `.bsn` file asset loader was not yet shipped in `0.19`.
3. **Breaking `0.18 -> 0.19` Churn to Avoid**: `0.19` introduced **Resources-as-Components** (requiring `Resource<Mutability = Mutable>` bounds in generic `ResMut` systems), split `audio` out of the `2d`/`3d`/`ui` feature collections, renamed `WgpuSettingsPriority::Compatibility` to `WgpuSettingsPriority::WebGPU`, and replaced `TextRoot`/`TextSpanComponent` with `TextSection`. Starting directly on **`0.19+`** avoids paying this migration cost on fresh `#28437` editor code.

---

## History & Evolution

- **`Bevy 0.16` (Apr 24, 2025)**: GPU-driven 3D rendering, `Result<(), BevyError>`, `children![]` hierarchy spawning.
- **`Bevy 0.17` (Sep 30, 2025)**: Introduced `bevy_ui_widgets`, `experimental_bevy_feathers`, `bevy_solari`, and `http://`/`https://` asset loading (`ureq` / `fetch`).
- **`Bevy 0.18` (Jan 13, 2026)**: Added Cargo Feature Collections (`2D`/`3D`/`UI`) and automatic 8-direction gamepad UI navigation.
- **`Bevy 0.19` (Jun 19, 2026)**: Landed `bsn!`, ported `Feathers` to BSN, graduated `bevy_feathers`, added `EditableText` and App Settings, and shipped Resources-as-Components.

---

## Trade-Offs, Failure Modes & Operational Risks

| Risk                                   | Mechanism                                                                                             | Mitigation                                                                                                       |
| :------------------------------------- | :---------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------- |
| **Pre-BSN Throwaway UI Code**          | Building on `0.18`'s `experimental_bevy_feathers` requires rewriting onto `bsn!` in `0.19`            | Target `Bevy 0.19+` (`bevy_feathers` + `bsn!`) directly for all new editor/inspector tooling                     |
| **HTTP Asset CORS / Offline Failures** | Browser `fetch()` fails silently or blocks on missing CORS headers; offline play breaks without cache | Serve immutable hashed assets with explicit CORS headers; bundle core arcade fallback assets locally             |
| **Unverified Remote Assets**           | `http://` asset loader trusts transport TLS rather than BLAKE3 hashes                                 | Address assets by BLAKE3 digest in URLs and verify cartridge binaries in the Roc host loader                     |
| **Wasm Feature Bloat**                 | Leaving `default-features = true` bloats Wasm to `~31 MB` uncompressed                                | Use `default-features = false` + `2d` + `ui` + `bevy_feathers` + `http` + `opt-level="z"` + LTO + `wasm-opt -Oz` |

---

## Cross-Platform, Wasm & Android Implications

- **Native Desktop (`Linux` / `macOS` / `Windows`)**: `ureq` HTTP streaming + `bevy_feathers` + `App Settings` gives `#28437` a zero-Electron, native Rust arcade workbench.
- **Browser (`wasm32`)**: `fetch`-backed HTTP assets work seamlessly for web-hosted cartridge inspectors, provided CORS and Brotli (`.wasm.br`) compression are configured.
- **Android (`arm64-v8a`)**: Feathers is desktop/editor-oriented (small dropdowns, number inputs); do not use `bevy_feathers` for phone touch gameplay UIs.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Release Notes & Migration Guides)

- `Bevy 0.17` (Sep 30, 2025) introduced `bevy_ui_widgets`, `experimental_bevy_feathers`, and `http://`/`https://` asset paths (`ureq` on native, `fetch` on Wasm); `Bevy 0.18` shipped Jan 13, 2026 ([Bevy `0.17` Release Notes](https://bevy.org/news/bevy-0-17/), [Bevy `0.18` Release Notes](https://bevy.org/news/bevy-0-18/)).
- `Bevy 0.19` (Jun 19, 2026) introduced `BSN` (`bsn!` macro; no first-party `.bsn` file loader yet), ported `Feathers` to `BSN`, promoted `experimental_bevy_feathers` to `bevy_feathers` (`PR #24108`), added `EditableText`, number input, dropdown menu button, menu divider, and official App Settings, and shipped breaking changes including Resources-as-Components and separating `audio` from `2d`/`3d`/`ui` ([Bevy `0.19` Release Notes](https://bevy.org/news/bevy-0-19/), [Bevy `0.18` to `0.19` Migration Guide](https://bevy.org/learn/migration-guides/0-18-to-0-19/)).
- A stripped 2D Bevy Wasm binary compresses to `~2.6 MB` Brotli (`9 MB` uncompressed vs. `31 MB` default features) ([Building a Game with Bevy for the Web](http://www.webassembly-wasm.com/production-wasm-workloads-and-deployment/graphics-games-and-simulation/building-a-game-with-bevy-for-the-web/)).

### Vendor Claims

- Bevy contributors state that with `bsn!` and the `0.19` stabilization cycle, `bevy_feathers` is now stable enough for broad use in editor tooling ([Bevy `0.18` to `0.19` Migration Guide](https://bevy.org/learn/migration-guides/0-18-to-0-19/)).

### Speculation & Open Engineering Questions

- **First-Party `.bsn` Asset Loader Timeline**: Once Bevy ships a first-party `.bsn` file loader (post-`0.19`), `#28437` arcade themes and inspector layouts could be hot-reloaded as declarative `.bsn` assets over HTTP without recompiling Rust.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **Roc (`#28437` ROC Arcade)**: Build the cartridge inspector/debugger on **`Bevy 0.19+` (`bevy_feathers` + `bsn!` + HTTP assets)** rather than `0.18`, while keeping the player-facing 298-game browser portal on a `< 250 KB` Canvas2D/WebGL2 shim.
- **Launchpad**: Hosts the reproducible Nix build for the Bevy inspector workbench and validates Wasm Brotli budgets in CI.
- **Fleet**: Serves immutable, CORS-enabled, BLAKE3-addressed cartridge assets consumed by Bevy's `ureq`/`fetch` `AssetServer`.
- **`id` & Super**: Keep embedded social arcade previews lightweight (Canvas2D/WebGL2) and link out to the full Bevy workbench only for creators/debuggers.

---

## Bidirectional Cross-Links

- [`Bevy 0.16`–`0.18`: GPU-Driven 3D Rendering, `Feathers`/`bevy_ui_widgets`, `Solari` GI & HTTP/Wasm Assets (2026)](bevy-016-to-018-gpu-driven-feathers-solari-http-assets-2026.md)
- [Cross-Cutting Latency Ladder](../crosscutting/latency-ladder.md)
- [Evaluating a Thin `Bevy 0.18` `wgpu`/WebGPU Host Shell for `ROC Arcade` (`#28437`)](../games-and-engines/bevy-018-ecs-relationships-and-webgpu-host-for-roc-arcade.md)
- [Evaluating `Bevy 0.20` `2D` Feature Collection & `subsecond` Hotpatching for `#28437` ROC Arcade Tooling](../games-and-engines/bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md)

## Primary Citations

- [Bevy Official — `Bevy 0.19` Release Notes (`BSN`, `bevy_feathers`, `EditableText`, App Settings, Jun 19, 2026)](https://bevy.org/news/bevy-0-19/)
- [Bevy Official — `0.18` to `0.19` Migration Guide (`PR #24108` `bevy_feathers` graduation, Resources-as-Components)](https://bevy.org/learn/migration-guides/0-18-to-0-19/)
- [Bevy Official — `Bevy 0.18` Release Announcement (Jan 13, 2026)](https://bevy.org/news/bevy-0-18/)
- [Bevy Official — `Bevy 0.17` Release Notes (`Feathers`, HTTP/Wasm Assets, Sep 30, 2025)](https://bevy.org/news/bevy-0-17/)
- [WebAssembly (Wasm) — Building a Game with Bevy for the Web (`31 MB -> 2.6 MB` Brotli)](http://www.webassembly-wasm.com/production-wasm-workloads-and-deployment/graphics-games-and-simulation/building-a-game-with-bevy-for-the-web/)
