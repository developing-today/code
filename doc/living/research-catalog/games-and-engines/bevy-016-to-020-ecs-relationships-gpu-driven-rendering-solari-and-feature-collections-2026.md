---
slug: bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026
title: "Bevy 0.16–0.20 (Apr 2025 – Oct 2026): ECS Relationships, GPU-Driven Rendering (3.3x FPS), Solari Raytracing, Rust Hotpatching & Cargo Feature Collections"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md
---

# `Bevy 0.16`–`0.20` (Apr 2025 – Oct 2026): ECS Relationships, GPU-Driven Rendering (`3.3x` FPS), `Solari` Raytracing, Rust Hotpatching & Cargo Feature Collections

## Summary

Across five major releases from **`Bevy 0.16` (Apr 24, 2025)** through **`Bevy 0.20` (Oct 8, 2026)**, Rust's flagship MIT/Apache-2.0 data-driven engine matured rapidly across architecture, rendering, and developer velocity: introducing **ECS Relationships & Immutable Components (`0.16`)**, **GPU-driven 3D rendering (`33.55 ms -> 10.16 ms`)**, **`Bevy Solari` raytraced lighting & Dioxus `subsecond` Rust hotpatching (`0.17`)**, **Cargo Feature Collections (`2D`/`3D`/`UI`) & automatic 8-direction gamepad UI navigation (`0.18`)**, and two further 2026 releases (`0.19` Jun 19 & `0.20` Oct 8).

## Architecture & Evolution

- **`Bevy 0.16` (Apr 24, 2025)**:
  - **Immutable Components & Relationships**: Built-in `ChildOf`/`Children` hierarchies (`children![...]`) kept automatically synchronized via hooks, eliminating manual parent/child desync bugs.
  - **GPU-Driven 3D Rendering**: Cut a heavy Linux/Vulkan scene on mobile RTX 4090 from `33.55 ms` (~`30 FPS`) to `10.16 ms` (~`101 FPS`).
- **`Bevy 0.17` (Sep 30, 2025)**:
  - **Rust Hotpatching (`subsecond` by Dioxus)**: Opt-in live hot-reloading of Bevy ECS systems without restarting the process.
  - **UI & 2D Foundations**: Experimental **Headless UI Widgets** + **`Bevy Feathers`** tooling widgets, **Tilemap Chunk Rendering**, HTTP/HTTPS Web Assets, and Reflect auto-registration.
  - **3D Rendering**: Experimental **`Bevy Solari`** real-time raytracing, BVH virtual geometry culling (lifting the $2^{24}$ cluster limit; `2.2 ms -> 1.3 ms`), DLSS, and raymarched atmosphere.
- **`Bevy 0.18` (Jan 13, 2026) -> `0.19` (Jun 19, 2026) -> `0.20` (Oct 8, 2026)**:
  - **Cargo Feature Collections (`0.18`)**: Scenario-driven features (`2D`, `3D`, `UI`) let apps compile _only_ the subsystems they actually use—directly reducing compile times and binary bloat.
  - **Automatic 8-Direction Gamepad UI Navigation (`0.18`)**: Automatically computes nearest UI neighbors across 8 compass directions by distance, alignment, and overlap—zero manual focus wiring for arcade menus!
  - `Solari` gained specular reflections and soft directional shadows; PBR Fresnel over-brightness was fixed.

## Design Trade-Offs & Failure Modes

- **Breaking Release Cadence**: Five major releases in 18 months (`0.16` -> `0.20`) mean third-party ecosystem crates lag each bump and require periodic migration guides.
- **Wasm Binary Footprint**: Even with `2D` Feature Collections, a full Bevy Wasm build remains multi-megabyte compared to a tiny `#28437` ROC Arcade pure-Wasm cartridge runner.

## Cross-Platform, Wasm & Android Implications

- Compiles across Linux/macOS/Windows/Android/iOS and Web (`WebGL2`/`WebGPU`); `0.18`'s automatic gamepad navigation and `0.17`'s Web Assets make Bevy a strong candidate for rich 2D/3D Rust apps or editor shells.

## Concrete Relevance to `developing-today/code`

- **Rust Game/Editor Host**: Evaluate **[`Bevy 0.20` `2D` feature collection & `subsecond` hotpatching for `#28437` ROC Arcade host/tooling](bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Release dates (`0.16` Apr 24, 2025; `0.17` Sep 30, 2025; `0.18` Jan 13, 2026; `0.19` Jun 19, 2026; `0.20` Oct 8, 2026) and features/benchmarks (`33.55 ms -> 10.16 ms` GPU-driven 3D, `2.2 ms -> 1.3 ms` BVH virtual geometry, `subsecond` hotpatching, `Solari`, `Feathers`, Cargo Feature Collections, 8-direction gamepad UI navigation) are verified from `bevy.org/news/`.

## Primary Citations

- [Bevy News Index (`0.16` through `0.20`, Oct 8, 2026)](https://bevy.org/news/)
- [Bevy `0.18` Release Notes (Cargo Feature Collections & 8-Direction Gamepad Navigation, Jan 13, 2026)](https://bevy.org/news/bevy-0-18/)
- [Bevy `0.17` Release Notes (`Solari`, `subsecond` Hotpatching, `Feathers`, Tilemap Chunks, Sep 30, 2025)](https://bevy.org/news/bevy-0-17/)
- [Bevy `0.16` Release Notes (ECS Relationships & GPU-Driven Rendering, Apr 24, 2025)](https://bevy.org/news/bevy-0-16/)
