---
slug: bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host
title: "Evaluating Bevy 0.20 2D Feature Collection & subsecond Hotpatching for #28437 ROC Arcade Tooling"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md
  - bevy-018-ecs-relationships-and-webgpu-host-for-roc-arcade.md
  - bevy-018-automatic-gamepad-nav-and-feathers-for-roc-arcade-shell.md
  - bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade.md
  - bevy-019-bsn-resources-as-components-gpu-clustering-and-bevy-ggrs-022-2026.md
---

# Evaluating `Bevy 0.20` `2D` Feature Collection & `subsecond` Hotpatching for `#28437` ROC Arcade Tooling

## Executive Summary

Across **`Bevy 0.17` → `0.20` (Sep 2025 – Oct 2026)**, three ergonomics milestones transformed Bevy from a heavy 3D-first engine into a compelling **desktop arcade launcher and developer tooling shell** for `#28437` ROC Arcade: (1) **Cargo Feature Collections (`2D` / `3D` / `UI`, introduced `0.18`)** that strip 3D PBR/glTF/Solari subsystems cleanly, (2) **Dioxus `subsecond` Rust hotpatching (`0.17+`)** that live-reloads Bevy ECS systems without restarting the process, and (3) **automatic 8-direction gamepad UI navigation (`0.18+`) + `Bevy Feathers` headless tooling widgets (`0.17+`)**.

**Recommendation for `#28437` Tooling**: Use **`Bevy 0.20` with the `2D` + `UI` Cargo Feature Collections and `subsecond` hotpatching** for the native desktop **ROC Arcade cabinet launcher, cartridge debugger, and level/palette inspector**, while keeping the browser cartridge runner on a lightweight `< 250 KB` WebGL2/Canvas2D (or thin `SDL3`/`wgpu`) host where Bevy's `~2.6 MB` Brotli Wasm floor is unnecessary overhead.

---

## Architecture, Feature Collections & Hotpatch Workflow

### Key Question 1: Compile Time & Wasm Size (`Bevy` `2D` Feature Collection vs. Thin `SDL3`/`wgpu`)

Historically, trimming Bevy meant manually disabling `default-features = false` and maintaining a brittle list of 20+ internal feature flags across minor upgrades. `Bevy 0.18` introduced scenario-driven **Cargo Feature Collections** (`2D`, `3D`, `UI`), letting tooling crates opt into only the 2D sprite/tilemap/UI pipeline.

| Metric                        | Bevy Default (`3D` + `2D` + `UI`)        | Bevy `2D` Feature Collection (`0.18`–`0.20`)                                  | Thin `SDL3` / Bare `wgpu` Host                               |
| :---------------------------- | :--------------------------------------- | :---------------------------------------------------------------------------- | :----------------------------------------------------------- |
| **Uncompressed Wasm**         | `~31 MB`                                 | `~14 MB` (flags only) → `~9 MB` (`opt-level="z"` + LTO + `wasm-opt -Oz`)      | `~1.5–4.0 MB` (`wgpu`) / `< 0.5 MB` (Canvas2D)               |
| **Brotli Wasm Wire Size**     | `~8–10 MB`                               | **`~2.6 MB`** floor (`5–20 MB` full games)                                    | `~0.5–1.4 MB` (`wgpu`) / `< 0.15 MB` (Canvas2D)              |
| **Incremental Dev Loop**      | Slow full relink without dynamic linking | Fast with `2D`-only crate graph + **`subsecond`** live ECS system hotpatching | Very fast native C/Rust rebuilds, but manual UI/input wiring |
| **Built-In UI & Gamepad Nav** | Full (`Feathers` + 8-dir auto-nav)       | Full (`Feathers` + 8-dir auto-nav)                                            | Must integrate `egui`/custom focus graph manually            |

**`subsecond` Hotpatching Mechanics (`0.17+`)**:

- Integrates Dioxus's `subsecond` jump-table patcher directly into Bevy's ECS schedule so modifying Rust system bodies (UI layout tweaks, CRT uniform math, input mappings, inspector panels) patches function pointers in-place **without tearing down the `wgpu` swapchain, losing Roc cartridge state, or reloading assets**.
- Structural changes (adding/removing ECS `Component` fields or changing `#[repr]` layouts) still require a normal cold restart—making `subsecond` ideal for rapid UI/shader/tooling polish alongside Roc's own fast cartridge rebuilds.

### Key Question 2: Gamepad Menu Ergonomics (`0.18` Automatic 8-Direction Directional Navigation)

Traditional arcade cabinet launchers require hand-maintaining brittle focus graphs (`next_up`, `next_down`, `next_left`, `next_right`) every time a game grid changes aspect ratio or filter count.

`Bevy 0.18`'s **Automatic 8-Direction Gamepad UI Navigation** eliminates manual focus wiring:

1. **Geometric Neighbor Scoring**: Computes the nearest focusable UI node across all 8 compass directions (`N`, `NE`, `E`, `SE`, `S`, `SW`, `W`, `NW`) automatically from live layout geometry using distance, directional alignment, and axis overlap.
2. **Arcade Launcher Prototype Pattern**:
   - Render the 298-game ROC Arcade catalog as a responsive CSS-Flex/Grid `bevy_ui` tile grid + `Bevy Feathers` sidebar filters (Genre, Players, Favorites).
   - Mark each cartridge card and filter chip focusable; D-pad and left-stick inputs navigate seamlessly across variable-width rows and jump cleanly between the filter rail and cartridge grid with zero hard-coded focus links.
   - Pair with `0.17`'s **Headless UI Widgets** so cabinet themes (CRT phosphor, minimal dark, high-contrast handheld) skin the same accessible focus state machine without rewriting navigation logic.

---

## History & Evolution (`Bevy 0.16` → `0.20`)

- **`0.16` (Apr 24, 2025)**: ECS Relationships (`ChildOf`/`Children`), Immutable Components, GPU-driven 3D rendering (`33.55 ms -> 10.16 ms`).
- **`0.17` (Sep 30, 2025)**: `subsecond` Rust hotpatching, experimental Headless UI Widgets & `Bevy Feathers`, Tilemap Chunk Rendering, HTTP/HTTPS Web Assets, and `Bevy Solari` raytracing.
- **`0.18` (Jan 13, 2026)**: Cargo Feature Collections (`2D`/`3D`/`UI`) and automatic 8-direction gamepad UI navigation.
- **`0.19` (Jun 19, 2026) → `0.20` (Oct 8, 2026)**: Continued cadence of quarterly releases refining BSN/resources-as-components, `bevy_ggrs` compatibility, and 2D/UI ergonomics.

---

## Trade-Offs, Failure Modes & Operational Risks

| Risk                                   | Mechanism                                                                       | Mitigation                                                                                                                             |
| :------------------------------------- | :------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------- |
| **Quarterly Breaking Churn**           | 5 major releases in 18 months (`0.16` → `0.20`) cause companion-crate lag       | Isolate Bevy strictly to the launcher/debugger crate; keep all 298 Roc games independent of Bevy versions                              |
| **`subsecond` Structural Limits**      | Changing struct layouts/component types invalidates in-place jump-table patches | Use `subsecond` for system logic/UI/shader iteration; fall back to `cargo run` on schema changes                                       |
| **Wasm Size Floor (`~2.6 MB` Brotli)** | Even with `2D` Feature Collection, `wgpu` + Naga + ECS remains multi-MB         | Ship `Bevy 0.20` `2D` for native desktop/kiosk cabinets and optional heavy web demos; keep instant web catalog on thin HTML5/WebGL2    |
| **Dynamic Focus Ambiguity**            | Irregularly spaced UI grids can surprise 8-direction geometric heuristics       | Keep arcade launcher cards on a consistent grid alignment and add explicit edge-wrap overrides only for top/bottom carousel boundaries |

---

## Cross-Platform, Wasm & Android Implications

- **Linux / macOS / Windows Cabinets**: Prime target for `Bevy 0.20` `2D` + `Feathers` + `subsecond` hotpatching—native Vulkan/Metal/D3D12 performance with effortless controller-first navigation.
- **Browser (`wasm32`)**: `0.17`'s HTTP/HTTPS Web Assets allow streaming cartridge thumbnails and metadata directly over HTTP, but the `~2.6 MB` Brotli Wasm floor still makes it heavier than a thin JS/WebGL2 web portal.
- **Android (`arm64-v8a`)**: Works on Android gamepads/handhelds (Retroid, Odin, Steam Deck Linux) when compiled with `NDK r28+` `16 KB` ELF alignment.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Release Notes & Benchmarks)

- `Bevy 0.17` (Sep 30, 2025) shipped opt-in `subsecond` Rust hotpatching (by Dioxus), experimental Headless UI Widgets, `Bevy Feathers`, Tilemap Chunk Rendering, and HTTP/HTTPS Web Assets ([Bevy `0.17` Release Notes](https://bevy.org/news/bevy-0-17/)).
- `Bevy 0.18` (Jan 13, 2026) shipped Cargo Feature Collections (`2D`/`3D`/`UI`) and automatic 8-direction gamepad UI navigation based on distance, alignment, and overlap; `Bevy 0.19` shipped Jun 19, 2026 and `Bevy 0.20` shipped Oct 8, 2026 ([Bevy `0.18` Release Notes](https://bevy.org/news/bevy-0-18/), [Bevy News Index](https://bevy.org/news/)).
- Stripping unused Bevy features + `opt-level="z"` + LTO + `wasm-opt -Oz` reduces a 2D Bevy Wasm binary from `31 MB` to `9 MB` uncompressed / `2.6 MB` Brotli ([Building a Game with Bevy for the Web](http://www.webassembly-wasm.com/production-wasm-workloads-and-deployment/graphics-games-and-simulation/building-a-game-with-bevy-for-the-web/), [Pita Bevy Wasm Shrinking Guide](https://pita.sh/blog/how-to-shrink-bevy-wasm-bundle-size)).

### Vendor Claims

- Bevy release notes highlight Cargo Feature Collections as significantly reducing compile times and binary bloat for 2D-only projects and `subsecond` as enabling near-instant system iteration ([Bevy `0.18` Release Notes](https://bevy.org/news/bevy-0-18/), [Bevy `0.17` Release Notes](https://bevy.org/news/bevy-0-17/)).

### Speculation & Open Engineering Questions

- **Exact `0.20` `2D`-Only Clean-Build Timing on Nix**: Measure clean vs. incremental `cargo build --no-default-features --features 2d` times inside `developing-today/code`'s Nix devShell against the thin `SDL3` host to confirm the exact developer-velocity crossover.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **Roc (`#28437` ROC Arcade Tooling)**: Ideal native cabinet launcher, gamepad-navigable 298-game selector, and live-hotpatched debugger/inspector for Roc cartridges.
- **Launchpad**: Can package the `Bevy 0.20` `2D` launcher as a Nix flake app (`nix run .#roc-arcade-launcher`) with `subsecond` enabled in dev builds and stripped LTO binaries in release builds.
- **`id`, Super & Fleet**: Fleet serves cartridge manifests and thumbnails consumed via Bevy's HTTP/HTTPS Web Assets; `id` keeps browser-embedded arcade previews on the lightweight `< 250 KB` host.

---

## Bidirectional Cross-Links

- [`Bevy` `0.16`–`0.20`: ECS Relationships, GPU-Driven Rendering, `Solari`, Hotpatching & Cargo Feature Collections (2026)](bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
- [Evaluating a Thin `Bevy 0.18` `wgpu`/WebGPU Host Shell for `ROC Arcade` (`#28437`)](bevy-018-ecs-relationships-and-webgpu-host-for-roc-arcade.md)
- [`Bevy 0.18` Automatic Gamepad Nav & Feathers for ROC Arcade Shell](bevy-018-automatic-gamepad-nav-and-feathers-for-roc-arcade-shell.md)
- [`Bevy 0.20` `2D` Feature Collection vs. `SDL3` for ROC Arcade](bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade.md)
- [`Bevy 0.19`: BSN, Resources-as-Components, GPU Clustering & `bevy_ggrs 0.22` (2026)](bevy-019-bsn-resources-as-components-gpu-clustering-and-bevy-ggrs-022-2026.md)

## Primary Citations

- [Bevy `0.18` Release Notes — Cargo Feature Collections & Automatic 8-Direction Gamepad UI Navigation (Jan 13, 2026)](https://bevy.org/news/bevy-0-18/)
- [Bevy `0.17` Release Notes — `subsecond` Hotpatching, Headless UI & `Bevy Feathers` (Sep 30, 2025)](https://bevy.org/news/bevy-0-17/)
- [Bevy Official News Index (`0.16` through `0.20`, Oct 8, 2026)](https://bevy.org/news/)
- [WebAssembly (Wasm) — Building a Game with Bevy for the Web (`31 MB -> 2.6 MB` Brotli)](http://www.webassembly-wasm.com/production-wasm-workloads-and-deployment/graphics-games-and-simulation/building-a-game-with-bevy-for-the-web/)
- [Pita — How to Shrink a Bevy WebAssembly Game for the Web (Dec 1, 2026)](https://pita.sh/blog/how-to-shrink-bevy-wasm-bundle-size)
