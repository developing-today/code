---
slug: bevy-016-to-018-gpu-driven-feathers-solari-http-assets-2026
title: "Bevy 0.16–0.18 (Apr 2025–Jan 2026): GPU-Driven 3D Rendering, Feathers/bevy_ui_widgets, Solari GI & HTTP/Wasm Assets"
category: engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - bevy-018-http-asset-loader-and-feathers-for-roc-host.md
  - ../crosscutting/latency-ladder.md
---

# `Bevy 0.16`–`0.18` (Apr 2025–Jan 2026): GPU-Driven 3D Rendering, `Feathers`/`bevy_ui_widgets`, `Solari` GI & HTTP/Wasm Assets

## Summary

Across **`Bevy 0.16`** (Apr 24, 2025), **`Bevy 0.17`** (Sep 30, 2025), and **`Bevy 0.18`** (Jan 13, 2026), Rust's flagship ECS engine delivered major architectural strides: **GPU-driven 3D rendering** (cutting 1,300-instance render time from **2.2 ms -> 1.3 ms** in `0.17`), ergonomic **`Result<(), BevyError>`** systems/observers, headless **`bevy_ui_widgets`** + utilitarian **`Feathers`** editor UI, experimental **`bevy_solari`** raytraced GI, and built-in **`http://`/`https://` asset loading** (`ureq` on native, `fetch` on Wasm).

## Architecture & Evolution

- **`Bevy 0.16` (Apr 24, 2025)**:
  - Introduced **GPU-driven 3D rendering** (CPU builds compact integer-ID draw lists, rarely >15 even in large scenes), immutable components, entity cloning, `children![]` hierarchy spawning, `Result<(), BevyError>` return ergonomics for `?` error propagation, procedural atmospheric scattering, and improved `MeshletMesh` virtual geometry clustering.
- **`Bevy 0.17` (Sep 30, 2025) & `0.18` (Jan 13, 2026)**:
  - **UI Foundation**: Added headless **`bevy_ui_widgets`** and opinionated **`Feathers`** (under `experimental_bevy_feathers`) for editor/tool UIs—explicitly planned to migrate onto **`BSN`** (Bevy's Next-Gen Scene/UI System).
  - **Rendering & Web Assets**: Added **`bevy_solari`** (early raytraced GI, not yet production-ready), `AtmosphereMode::Raymarched` for orbital/flight-sim views, light cookies (`PointLightTexture` / `SpotLightTexture` / `DirectionalLightTexture`), and **HTTP/HTTPS asset paths** powered by `ureq` (native) and `fetch` (Wasm).
  - **Performance**: `0.17` reported **1.3 ms vs. 2.2 ms** GPU time on 1,300-instance scenes (**+30% GPU time for ~8x scene complexity**).

## Design Trade-Offs & Failure Modes

- **2D Pipeline Lag**: GPU-driven rendering in `0.16` covered only the 3D pipeline (2D sprites/UI and morph-target meshes remained CPU-driven).
- **Pre-1.0 Breaking Churn**: `Feathers`, `bevy_ui_widgets`, and `bevy_solari` are explicitly experimental with expected breaking API changes across `0.17` -> `0.18`+.

## Cross-Platform, Wasm & Android Implications

- Built-in `http`/`https` asset streaming via `fetch` on Wasm directly simplifies browser-hosted cartridge/asset shells; WebGL 2 lacks full GPU-driven features though material-allocator packing still helps.

## Concrete Relevance to `developing-today/code`

- **ROC Arcade (`#28437`) Host Reference**: Evaluate **[`Bevy 0.18`'s `http://` Wasm asset loader and `Feathers` editor UI](bevy-018-http-asset-loader-and-feathers-for-roc-host.md)** for optional native/Wasm arcade host shells and debugging overlays.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Release dates (`0.16` Apr 24, 2025; `0.17` Sep 30, 2025; `0.18` Jan 13, 2026), GPU-driven 3D rendering, `Result<(), BevyError>`, `children![]`, `bevy_ui_widgets`, `experimental_bevy_feathers` + `BSN` migration plan, `bevy_solari`, `AtmosphereMode::Raymarched`, `ureq`/`fetch` HTTP/HTTPS asset paths, and `2.2 ms -> 1.3 ms` GPU benchmark are verified from `bevy.org/news/`.

## Primary Citations

- [Bevy Official — `Bevy 0.18` Release Announcement (Jan 13, 2026)](https://bevy.org/news/bevy-0-18/)
- [Bevy Official — `Bevy 0.17` Release Notes (`Feathers`, `bevy_solari`, HTTP/Wasm Assets, `1.3 ms` GPU Time, Sep 30, 2025)](https://bevy.org/news/bevy-0-17/)
- [Bevy Official — `Bevy 0.16` Release Notes (GPU-Driven 3D, `BevyError`, `children![]`, Apr 24, 2025)](https://bevy.org/news/bevy-0-16/)
