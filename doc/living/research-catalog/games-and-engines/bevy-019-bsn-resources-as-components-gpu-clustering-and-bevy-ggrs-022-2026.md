# Bevy 0.19 (June 2026): BSN, Resources-as-Components, Render-Graph-as-Systems, GPU Clustering & bevy_ggrs 0.22.0

- **Slug**: `bevy-019-bsn-resources-as-components-gpu-clustering-and-bevy-ggrs-022-2026`
- **Category**: Rust Game Engines, ECS Architecture, WebGPU & Rollback Netcode
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Bevy 0.19 BSN, Headless glTF & bevy_ggrs 0.22 for ROC Arcade Starter](./bevy-019-bsn-headless-gltf-and-ggrs-022-for-roc-arcade-starter.md)
  - [Bevy 0.17 & 0.18 (Sep 2025–Jan 2026): Solari Raytracing, Feathers UI & Gamepad Nav](./bevy-017-and-018-sep-2025-to-jan-2026-solari-raytracing-feathers-headless-ui-subsecond-hotpatching-and-automatic-gamepad-nav-2026.md)
  - [GGRS & Matchbox Rust/Wasm Deterministic Rollback Netcode Over WebRTC (2026)](./ggrs-and-matchbox-rust-wasm-deterministic-rollback-netcode-over-webrtc-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Released on **June 19, 2026** (261 contributors, 1,185 PRs, following `0.18` on January 13, 2026), **Bevy `0.19`** marks a structural turning point for Rust game engines and tool shells ([Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/), [Bevy News](https://bevy.org/news/)). It lands **BSN (Bevy Scene Notation)** via the `bsn!` macro for composable, patchable, dependency-aware scenes; unifies **Resources-as-Components** and **Render-Graph-as-Systems**; graduates **Feathers** editor widgets out of experimental status; adds upstream **`EditableText`** input and an official **App Settings** persistence system; and inverts the `bevy_gltf` / `bevy_pbr` dependency so scenes can load headlessly without a renderer ([Migration Guide: 0.18 to 0.19](https://bevy.org/learn/migration-guides/0-18-to-0-19/)). One week later (June 26, 2026), **`bevy_ggrs 0.22.0`** shipped full `bevy ^0.19` + `ggrs ^0.13.0` support for deterministic P2P rollback netplay ([bevy_ggrs 0.22.0 on Docs.rs](https://docs.rs/crate/bevy_ggrs/latest)).

## 2. Key Architectural Changes & Benchmarks (`0.18` → `0.19`)

| Area                                      | What Changed in Bevy `0.19`                                                                                                                                                                                                                                                                                                                  | Practical Impact & Benchmarks                                                                                                                                  |
| ----------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **BSN (`bsn!`) & Feathers UI**            | New composable/patchable scene notation via `bsn!`; `experimental_bevy_feathers` graduated and ported to BSN; old `bevy_scene` renamed to `bevy_world_serialization` ([Bevy 0.19](https://bevy.org/news/bevy-0-19/), [0.18→0.19 Guide](https://bevy.org/learn/migration-guides/0-18-to-0-19/))                                               | Eliminates manual ECS/asset boilerplate when spawning UI trees, arcade HUDs, and editor panels                                                                 |
| **ECS & Headless Decoupling**             | **Resources-as-Components** (`#[derive(Resource)]` implements `Component` on abstract entities; `MapEntities` automatic); **inverted `bevy_gltf` / `bevy_pbr`**; `audio` no longer implied by `2d`/`3d`/`ui` ([0.18→0.19 Guide](https://bevy.org/learn/migration-guides/0-18-to-0-19/))                                                      | Enables headless server/CI asset validation and leaner 2D/Wasm builds without pulling audio or PBR crates                                                      |
| **GPU-Driven Rendering**                  | **Render-Graph-as-Systems**; **GPU clustering** for lights, light probes & decals; **Contact Shadows** (short-range screen-space raycasts); `WgpuSettingsPriority::Compatibility` → `WgpuSettingsPriority::WebGPU` ([Bevy 0.19](https://bevy.org/news/bevy-0-19/), [0.18→0.19 Guide](https://bevy.org/learn/migration-guides/0-18-to-0-19/)) | `many_lights` clustering improved ~**20x**; 1.6M unculled cubes dropped **93.1ms → 41.2ms** (culled **18.77ms / 53 FPS**); `bevy_city` renders 55,000 entities |
| **UI, Text & Settings**                   | Upstream **`EditableText`** component, font families & variable fonts, official **App Settings** file-to-ECS resource framework, vignette & lens distortion post-processing ([Bevy 0.19](https://bevy.org/news/bevy-0-19/))                                                                                                                  | Covers lobby text entry, cabinet keybindings/volume persistence, and retro CRT vignette without third-party crates                                             |
| **Rollback Netplay (`bevy_ggrs 0.22.0`)** | Targets `bevy ^0.19`, `ggrs ^0.13.0`, `seahash ^4.1`; `#[require(Rollback)]` + dedicated `GgrsSchedule` snapshotting registered components/resources ([Docs.rs](https://docs.rs/crate/bevy_ggrs/latest), [gschup/bevy_ggrs](https://github.com/gschup/bevy_ggrs))                                                                            | Drop-in deterministic rollback harness with `Session::SyncTest` for CI desync detection                                                                        |

## 3. Trade-Offs & Failure Modes

- **BSN Asset Files & Hot-Reloading Still Maturing**: In `0.19`, BSN is live in Rust code via `bsn!`, while `.bsn` external asset files and full BSN hot-reloading remain slated for follow-up releases ([Bevy 0.19](https://bevy.org/news/bevy-0-19/)).
- **Generic Resource Mutability Churn**: Under Resources-as-Components, generic systems mutating resources must now bound `R: Resource<Mutability = Mutable>`, and broad component queries must watch for conflicts with resource entities ([0.18→0.19 Guide](https://bevy.org/learn/migration-guides/0-18-to-0-19/)).
- **Unmaintained WebRTC Demo & Offline Matchmaking**: Both `ggrs` and `bevy_ggrs` note that their hosted demo matchmaking server and browser demo repo are unmaintained, so WebRTC/Wasm signaling must be self-hosted (e.g., Matchbox signaling on Cloudflare Workers / Durable Objects) ([gschup/ggrs](https://github.com/gschup/ggrs), [gschup/bevy_ggrs](https://github.com/gschup/bevy_ggrs)).

## 4. Concrete Relevance to `developing-today/code` (ROC Arcade Catalog `#28437`)

- **Leaner Headless & 2D/Wasm Arcade Shells**: Dropping implicit `audio` from `2d`/`ui` and decoupling `bevy_gltf` from `bevy_pbr` cuts compile times and Wasm bundle size when using Bevy `0.19` as a native/Wasm arcade host or headless `SyncTest` runner.
- **Turnkey Cabinet UI & Persistence**: Combining graduated **Feathers** widgets, **`EditableText`**, and the official **App Settings** framework replaces ad-hoc cabinet settings menus, while **`bevy_ggrs 0.22.0`**'s `Session::SyncTest` validates rollback determinism in CI.

## 5. Verification & Epistemic Notes

- **Verified Facts**: Bevy `0.19` release date (June 19, 2026; 261 contributors, 1,185 PRs), `0.18` release date (Jan 13, 2026), `bsn!`, Resources-as-Components, Render-Graph-as-Systems, `bevy_gltf`/`bevy_pbr` inversion, `audio` feature decoupling, `WgpuSettingsPriority::WebGPU` rename, GPU light clustering (~20x on `many_lights`), 1.6M cube timings (93.1ms → 41.2ms unculled; 18.77ms / 53 FPS culled), `bevy_city` (55,000 entities), Contact Shadows, `EditableText`, App Settings, and `bevy_ggrs 0.22.0` (June 26, 2026; `bevy ^0.19`, `ggrs ^0.13.0`) are verified from `bevy.org`, `docs.rs`, and `github.com/gschup/bevy_ggrs`.
