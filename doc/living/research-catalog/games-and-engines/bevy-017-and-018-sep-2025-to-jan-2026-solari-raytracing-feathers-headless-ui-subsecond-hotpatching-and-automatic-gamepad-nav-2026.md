---
slug: bevy-017-and-018-sep-2025-to-jan-2026-solari-raytracing-feathers-headless-ui-subsecond-hotpatching-and-automatic-gamepad-nav-2026
title: "Bevy 0.17 & 0.18 (Sep 2025 – Jan 2026): Solari Realtime Raytracing, Feathers Headless UI & Tooling Widgets, subsecond Rust Hotpatching, Automatic 8-Way Gamepad Navigation & wgpu WebGPU"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - bevy-018-automatic-gamepad-nav-and-feathers-for-roc-arcade-shell.md
  - sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md
---

# `Bevy 0.17` & `0.18` (Sep 2025 – Jan 2026): `Solari` Realtime Raytracing, `Feathers` Headless UI & Tooling Widgets, `subsecond` Rust Hotpatching, Automatic 8-Way Gamepad Navigation & `wgpu` WebGPU

## Summary

Across **`Bevy 0.17`** (Sep 30, 2025) and **`Bevy 0.18`** (Jan 13, 2026; 174 contributors, 659 PRs; MIT/Apache-2.0), Rust's flagship ECS engine closed major ergonomic gaps for both arcade/indie games and editor tooling: shipping **`Bevy Solari`** realtime raytraced lighting (with specular reflections & soft directional shadows in `0.18`), **`bevy_ui_widgets` (headless UI)** + **`Bevy Feathers`** tooling widgets, **`subsecond` (Dioxus) Rust ECS hotpatching**, **Automatic 8-Way Directional Gamepad/Keyboard UI Navigation**, **`Tilemap Chunk Rendering`**, `http`/`https` Web Assets, built-in **Frame Time Graphs**, and **Cargo Feature Collections**.

## Architecture & Evolution

- **UI & Arcade Ergonomics (`0.17` -> `0.18`)**:
  - **Automatic Directional Navigation (`0.18`)**: Computes nearest-neighbor UI focus across all 8 compass directions (weighing distance, alignment, and cardinal overlap) so gamepad & arrow-key menu navigation works out of the box with zero manual wiring!
  - **Headless `bevy_ui_widgets` + `Bevy Feathers`**: Separates accessible widget logic (`RadioButton`, `RadioGroup`, dynamic flipping `Popovers`) from opinionated editor styling (`ColorPlane` 2D picker, inspector controls).
- **Rendering & Iteration Speed**:
  - **`Bevy Solari`**: Realtime raytraced lighting (diffuse in `0.17`; specular/reflections + soft directional shadows in `0.18`) plus a reference pathtracer mode, alongside `wgpu` (Vulkan/Metal/D3D12/OpenGL/WebGPU), `KTX2`, `DLSS`, `Tilemap Chunk Rendering`, and customizable planetary atmospheres (`0.18`).
  - **`subsecond` Hotpatching (`0.17+`)**: Opt-in hot-reloading of Rust ECS systems without restarting the app—mitigating Rust's compile-link inner-loop friction.

## Design Trade-Offs & Failure Modes

- **Breaking Upgrade Churn & Editor Maturity**: Each minor Bevy release requires a migration guide, and first-party visual editor tooling (`bevy_editor`) remains experimental compared to `Godot 4.6`—making Bevy strongest for simulation-heavy ECS games, Rust-native arcade shells, and WebGPU targets.

## Cross-Platform, Wasm & Android Implications

- `wgpu` compiles cleanly to desktop, Android, and browser **WebGPU** (with `KTX2` texture compression and `http`/`https` Web Assets keeping browser download sizes compact).

## Concrete Relevance to `developing-today/code`

- **`ROC Arcade` (`#28437`) Frontend Shell**: Evaluate **[`Bevy 0.18`'s Automatic 8-Way Gamepad Navigation + `Feathers` widgets for the `ROC Arcade` launcher UI](bevy-018-automatic-gamepad-nav-and-feathers-for-roc-arcade-shell.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Bevy 0.17` (Sep 30, 2025: `Solari`, `bevy_ui_widgets`, `Feathers`, `subsecond` hotpatching, `Tilemap Chunk Rendering`, `DLSS`, Web Assets, Reflect auto-registration, Frame Time Graphs) and `Bevy 0.18` (Jan 13, 2026; 174 contributors, 659 PRs: `Solari` specular/soft shadows, Automatic 8-Way Directional Navigation, `Feathers` `ColorPlane` + Popovers, customizable atmospheres, Cargo Feature Collections) are verified directly from `bevy.org/news/bevy-0-17/` and `bevy.org/news/bevy-0-18/`.

## Primary Citations

- [Bevy Engine — `Bevy 0.18` Release Notes (Jan 13, 2026: 8-Way Gamepad Nav, `Solari` Specular, `Feathers` `ColorPlane`, Feature Collections)](https://bevy.org/news/bevy-0-18/)
- [Bevy Engine — `Bevy 0.17` Release Notes (Sep 30, 2025: `Solari`, `Feathers`, `subsecond` Hotpatching, `Tilemap Chunk Rendering`)](https://bevy.org/news/bevy-0-17/)
- [StraySpark — `Bevy 0.18` & `WebGPU` Indie Readiness Review (Apr 22, 2026)](https://www.strayspark.studio/blog/bevy-rust-game-engine-2026-indie-guide)
