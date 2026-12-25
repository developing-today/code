---
slug: bevy-017-to-019-solari-headless-ui-hotpatch-2026
title: "Bevy 0.17–0.19 (2025–2026): Solari Raytracing, Headless UI & Feathers, Subsecond Hotpatching, and Gamepad Auto-Navigation"
category: software-tools
lane: games-and-engines
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - bevy-subsecond-ecs-hotpatching-workflow.md
  - ../crosscutting/latency-ladder.md
---

# Bevy `0.17`–`0.19` (2025–2026): Solari Raytracing, Headless UI & Feathers, Subsecond Hotpatching, and Gamepad Auto-Navigation

## Summary

Across **Bevy `0.17`** (Sep 30, 2025), **`0.18`** (Jan 13, 2026), and **`0.19`** (Jun 19, 2026), Rust's flagship data-driven ECS game engine closed several long-standing production and ergonomics gaps: **Cargo Feature Collections** (`2D`/`3D`/`UI` compilation slices), **Headless UI Widgets (`bevy_ui_widgets`) + Feathers** tooling UI, **automatic 8-direction gamepad/keyboard UI navigation**, initial **[Dioxus `subsecond` Rust ECS hotpatching](bevy-subsecond-ecs-hotpatching-workflow.md)**, **Tilemap Chunk Rendering**, HTTP/HTTPS web assets, and **Bevy Solari** realtime raytraced lighting.

## Architecture & Evolution

- **Bevy `0.17` (Sep 30, 2025 — 278 contributors, 1,311 PRs)**:
  - **UI & Tooling Foundation**: Introduced `bevy_ui_widgets` (headless ECS components for `Button`, `Slider`, `Scrollbar`, `Checkbox`, `RadioButton`/`RadioGroup`) and **Bevy Feathers** (opinionated utilitarian editor/tooling widget set layered on top).
  - **Iteration & 2D/Web**: Integrated Dioxus `subsecond` for live Rust hotpatching of ECS systems without restarting the app, added **Tilemap Chunk Rendering**, **HTTP/HTTPS Web Assets**, Reflect auto-registration, built-in Frame Time Graphs, and BVH-culled virtual geometry.
  - **Rendering**: Debuted experimental **Bevy Solari** (both realtime raytraced mode and non-realtime reference pathtracer), raymarched procedural atmosphere (`AtmosphereMode::Raymarched`), light textures, and NVIDIA DLSS upscaling/AA.
- **Bevy `0.18` (Jan 13, 2026 — 174 contributors, 659 PRs)**:
  - **Compile-Time & Ergonomics**: Added scenario-driven **Cargo Feature Collections** (`2D`, `3D`, `UI`) so small 2D/arcade projects skip compiling unused 3D rendering crates; shipped first-party fly/pan cameras and dynamic flipping Popovers.
  - **Arcade/Console UX**: Added **automatic 8-compass-direction UI navigation** (scoring neighbor distance, alignment, and cardinal perpendicular overlap) so gamepads and arrow keys navigate menus with zero manual focus wiring.
  - **Solari & PBR**: Added specular reflections and physically-based soft directional shadows to Solari, plus a core Fresnel PBR fix eliminating overly glossy/bright materials.
- **Bevy `0.19` (Jun 19, 2026 — 261 contributors, 1,185 PRs)**: Continued the rapid 3–5 month release cadence on crates.io.

## Design Trade-Offs & Failure Modes

- **Pre-1.0 Breaking Churn**: Every 3–5 month release requires following a migration guide (`0.17 -> 0.18 -> 0.19`); long-lived arcade titles need strict workspace version pinning.
- **Experimental Subsystems**: `bevy_solari`, `bevy_ui_widgets`, `Feathers`, and `subsecond` hotpatching (ECS systems only) carry active limitations; DLSS is NVIDIA RTX-only.

## Cross-Platform, Wasm & Android Implications

- Cargo Feature Collections (`2D`/`UI`) dramatically shrink compile times and Wasm/Android binary footprints for 2D arcade games, while HTTP/HTTPS Web Assets and automatic gamepad navigation work cleanly across browser Wasm, desktop, and Android controllers.

## Concrete Relevance to `developing-today/code`

- **ROC Arcade Catalog (`#28437`) & Rust Host Shells**: Bevy `0.18+`'s `2D` feature collection, automatic 8-direction gamepad menu navigation, and Tilemap Chunk Rendering provide an immediate reference architecture for our Rust arcade host/launcher UI and Feathers-style debug overlays.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Release dates and contributor/PR counts for Bevy `0.17` (`2025-09-30`), `0.18` (`2026-01-13`), and `0.19` (`2026-06-19`), Solari modes/specular updates, `bevy_ui_widgets`/Feathers, Dioxus `subsecond` hotpatching, Cargo Feature Collections, and 8-direction UI auto-navigation are documented in official `bevy.org` release posts.

## Primary Citations

- [Bevy 0.17 Official Release Post (Sep 30, 2025)](https://bevy.org/news/bevy-0-17/)
- [Bevy 0.18 Official Release Post (Jan 13, 2026)](https://bevy.org/news/bevy-0-18/)
- [Bevy News Archive (including Bevy 0.19, Jun 19, 2026)](https://bevy.org/news/)
