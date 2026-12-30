---
slug: bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade
title: "Evaluating Bevy 0.20 (2D Cargo Feature Collection + Gamepad UI Nav) vs. SDL3 for #28437 ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - bevy-016-to-020-gpu-driven-rendering-relationships-solari-and-gamepad-ui-2026.md
  - bevy-018-automatic-gamepad-nav-and-feathers-for-roc-arcade-shell.md
  - bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md
  - sdl3-gpu-vs-wgpu-for-roc-arcade-host-shell.md
  - love-12-vs-defold-112-and-wgpu-2d-ergonomics-for-roc-arcade.md
---

# Evaluating `Bevy 0.20` (`2D` Cargo Feature Collection + Gamepad UI Nav) vs. `SDL3` for `#28437` ROC Arcade

## Summary

Comparing **`Bevy 0.20`** (released **October 8, 2026**, patch `0.20.1` October 28, 2026) with **`SDL3` (`SDL_GPU`)** for **`#28437` ROC Arcade** reveals a sharp architectural split between **launcher/cabinet UI productivity** and **minimalist cartridge-host determinism**. `Bevy 0.20` substantially improves 2D ergonomics and footprint control—adding **Sprite Render Backend Unification** (`#25432`), **2D Extended Materials**, **`FixedNode`** viewport-relative UI, **`CornerRadius`** elliptical borders (`#24779`), **`rem(1)`** default text scaling, **panic-to-error fallback handlers**, and splitting `bevy_shape` (`#25302`) / `bevy_curve` out of `bevy_math`, on top of `0.18`'s **`2D` / `UI` Cargo feature collections** and **automatic 8-direction gamepad UI navigation**. Yet `Bevy`'s rapid 3–4 month breaking-change cadence and ECS/Wasm binary overhead make it a poor fit for the core deterministic cartridge player runtime compared to a thin `SDL3` or bare `wgpu` shell. The pragmatic path for `ROC Arcade` is to keep the **cartridge host runtime minimal (`wgpu` or `SDL3`)**, and only adopt `Bevy 0.20` (`2D`+`UI`) for a dedicated desktop/cabinet frontend if a stripped Wasm/Linux prototype stays within strict binary and startup budgets.

## Architecture & Evolution

- **`Bevy 0.18` → `0.20.1` (Jan–Oct 2026)**:
  - **Modular Feature Collections (`0.18`)**: Scenario-based Cargo features (`2d`, `ui`, etc.) allow disabling 3D PBR, Solari raytracing, and unused asset loaders at compile time.
  - **2D & UI Modernization (`0.20`, Oct 8, 2026)**:
    - **Sprite Render Backend Unification (`#25432`)**: Replaced the legacy sprite backend with shared 3D rendering infrastructure, improving performance and enabling custom **Sprite Materials** and **2D Extended Materials**.
    - **Cabinet-Ready UI Primitives**: `0.18`'s **automatic 8-direction gamepad UI navigation** pairs with `0.20`'s **`FixedNode`** (viewport-anchored overlays independent of parent clipping/transforms), **`CornerRadius`** (`#24779`), **`rem(1)`** responsive default font sizing, and improved **BSN** declarative scene syntax (removing `template_value` wrappers).
    - **Resilience**: `0.20` converts ECS system panics into errors routed to a configurable fallback handler instead of unconditionally aborting the process—valuable for an arcade launcher hosting untrusted or experimental cartridges.
    - **Crate Splitting (`0.20` Migration Guide)**: `bevy_shape` (`#25302`) and `bevy_curve` were split out of `bevy_math`, further reducing minimal-feature dependency graphs.
- **`SDL3` (`SDL_GPU` + `SDL_Mixer` / Input)**:
  - Thin C library wrapping Vulkan, Metal, and D3D12 (`SDL_GPU`), native OS windowing, high-frequency gamepad/joystick polling (with `SDL_GameControllerDB`), and low-latency audio—with zero ECS, zero UI layout engine, and a stable C ABI.

## Mechanics, Protocols & State Models

| Dimension              | `Bevy 0.20` (`2D` + `UI` Features)                                | `SDL3` (`SDL_GPU` Host Shell)                   | Impact on `#28437` ROC Arcade                             |
| :--------------------- | :---------------------------------------------------------------- | :---------------------------------------------- | :-------------------------------------------------------- |
| Host architecture      | Full Rust ECS + `wgpu` + `bevy_ui` + `taffy` layout               | Minimal C window/input/audio/GPU loop           | `SDL3` maps 1:1 to a pure Roc fixed-timestep loop         |
| Cabinet gamepad UI nav | Built-in automatic 8-direction nearest-neighbor focus (`0.18+`)   | Must hand-roll focus graph & layout             | `Bevy 0.20` cuts launcher UI code dramatically            |
| 2D rendering pipeline  | Unified sprite backend (`#25432`) + 2D Extended Materials         | Custom `SDL_GPU` 2D batcher (or `SDL_Renderer`) | Both easily hit 60/120 FPS for 2D arcade titles           |
| API stability & churn  | Breaking minor release every ~3–4 months (`0.16`→`0.20` in 18 mo) | Stable C ABI across `3.x` series                | `Bevy` incurs recurring migration-guide maintenance       |
| Web / Wasm support     | Native `wgpu` WebGPU + WebGL2 + HTTP Web Assets                   | Emscripten C/Wasm toolchain (`SDL3` web port)   | Pure-Rust `wgpu` (with or without Bevy) avoids Emscripten |
| Panic isolation        | `0.20` panic-to-error fallback handler in ECS                     | Manual FFI boundary / `catch_unwind`            | Both require Wasm sandboxing for untrusted Roc carts      |

## Benchmarks, Performance & Operational Constraints

- **Compile Time & Binary Footprint**: Even with `default-features = false` and `features = ["2d", "ui"]`, a `Bevy 0.20` app pulls in `bevy_ecs`, `bevy_render`, `wgpu`, `naga`, `taffy`, and `cosmic-text`/`parley`, yielding substantially larger unoptimized compile times and stripped Wasm bundles than a minimal `SDL3` or bare `wgpu` host. Exact stripped Linux and brotli-compressed `wasm32` sizes for `Bevy 0.20.1` (`2d`+`ui`) vs. `SDL3` `SDL_GPU` must be measured directly in CI before committing the web shell to Bevy.
- **Input-to-Photon Latency**: Arcade cabinets demand tight frame pacing and low input lag. `SDL3` gives direct control over the event-poll → fixed-step → present loop without ECS schedule-stage overhead, whereas `Bevy` requires explicit `FixedUpdate` / render-extract tuning to avoid 1–2 frames of pipelined extraction latency.
- **Hot-Reload Ergonomics**: `Bevy 0.17+` integrates Dioxus `subsecond` Rust hotpatching for live UI iteration, whereas `SDL3` relies on fast C/Rust incremental rebuilds or dynamic cartridge reloading.

## Design Trade-Offs & Failure Modes

- **Breaking-Change Tax**: Moving from `0.19` to `0.20` required observer generic migrations (`B: Bundle` removed), `bevy_shape`/`bevy_curve` import updates, and BSN syntax edits. Pinning the `ROC Arcade` cartridge ABI to `Bevy` internals would break cartridges every quarter—the Roc cartridge ABI **must remain 100% engine-agnostic**.
- **Emscripten Friction with `SDL3` on Wasm**: Using `SDL3` in a Rust workspace targeting both native Linux/Android and `wasm32-unknown-unknown` introduces C/Emscripten build complexity (`wasm32-unknown-emscripten`) compared to pure-Rust `wgpu` + `winit`.
- **Launcher vs. Player Split**: If `ROC Arcade` uses `Bevy 0.20` for a rich cabinet launcher and `SDL3` for the cartridge player, two graphics/windowing stacks must coexist or hand off OS surfaces—adding complexity on Android and Wayland.

## Cross-Platform, Wasm & Android Implications

- **Linux / Handhelds / Cabinets**: `SDL3` excels on Linux handheld CFWs (muOS, KNULLI, ROCKNIX) and Steam Deck thanks to ubiquitous `SDL_GameControllerDB` mappings and tiny RAM/binary footprints.
- **Browser / Wasm**: `Bevy 0.20` compiles to pure `wasm32-unknown-unknown` (WebGPU/WebGL2) without Emscripten, though bundle size must be audited against the `~1.06 MB` Defold baseline.
- **Android**: `SDL3` has mature Android JNI/lifecycle integration, while `Bevy` on Android relies on `winit`/`android-activity` and requires careful surface-recreation testing.

## Concrete Relevance to `developing-today/code`

- **Roc (`#28437` ROC Arcade)**: Keep the **cartridge ABI strictly engine-agnostic** (pure `init`/`step`/`render -> List DrawCmd`). Prefer a single **minimal `wgpu` or `SDL3` host** for the cartridge player, and prototype the cabinet cartridge browser in `Bevy 0.20` (`2d` + `ui` + automatic 8-direction gamepad nav + `FixedNode`) specifically to benchmark stripped Wasm/Linux binary sizes before deciding whether to unify on bare `wgpu` or keep Bevy for the desktop cabinet shell.
- **`id` & `Super`**: Package the `ROC Arcade` host binaries reproducibly via Nix (`Super`) and stream content-addressed cartridges over `id` / `iroh-blobs` regardless of whether the host shell is `Bevy`, `SDL3`, or bare `wgpu`.
- **`Launchpad` & `Fleet`**: Serve the browser Wasm shell from `Launchpad` edge caches where smaller brotli payloads directly reduce cold-start latency.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Bevy 0.20` release date (Oct 8, 2026), `0.20.1` patch (Oct 28, 2026), Sprite Render Backend Unification (`#25432`), 2D Extended Materials, `FixedNode`, `CornerRadius` (`#24779`), `rem(1)` default font size, panic-to-error fallback handler, BSN syntax cleanup, and `bevy_shape` (`#25302`) / `bevy_curve` crate splits are verified directly from `bevy.org/news/bevy-0-20/`, `bevy.org/learn/migration-guides/0-19-to-0-20/`, and `crates.io/crates/bevy`. `Bevy 0.18`'s `2D`/`UI` Cargo feature collections and 8-direction gamepad UI navigation are verified from `bevy.org/news/bevy-0-18/`.
- **Vendor Claims**: `Bevy 0.20` release notes describe the unified sprite backend as yielding "improved performance in many cases" without publishing standardized 2D frame-time benchmarks.
- **Speculation / Benchmark Plan**: Exact stripped Linux binary size, brotli-compressed `wasm32` size, and input-to-photon latency deltas between `Bevy 0.20.1` (`2d`+`ui`) and `SDL3` `SDL_GPU` have not yet been measured in this repo and should be benchmarked in a `#28437` prototype harness.

## Primary Citations

- [Bevy News — `Bevy 0.20` Release Notes (Oct 8, 2026)](https://bevy.org/news/bevy-0-20/)
- [Bevy Docs — Migration Guide: `0.19` to `0.20`](https://bevy.org/learn/migration-guides/0-19-to-0-20/)
- [crates.io — `bevy` `0.20.1` (Oct 28, 2026)](https://crates.io/crates/bevy)
- [Bevy News — `Bevy 0.18` (`2D`/`UI` Feature Collections & Gamepad UI Nav, Jan 13, 2026)](https://bevy.org/news/bevy-0-18/)

## Related Research Catalog Entries

- [`Bevy 0.16`–`0.20` (Apr 2025–Oct 2026)](bevy-016-to-020-gpu-driven-rendering-relationships-solari-and-gamepad-ui-2026.md)
- [`Bevy 0.18` Automatic Gamepad Nav & `Feathers` for `ROC Arcade` Shell](bevy-018-automatic-gamepad-nav-and-feathers-for-roc-arcade-shell.md)
- [`Bevy 0.20` `2D` Feature Collection & `subsecond` Hotpatch for Roc Host](bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md)
- [`SDL3` GPU vs. `wgpu` for `ROC Arcade` Host Shell](sdl3-gpu-vs-wgpu-for-roc-arcade-host-shell.md)
- [Comparing `LÖVE 12.0`, `Defold 1.12` & a Lean `wgpu` Host for `ROC Arcade` 2D Ergonomics](love-12-vs-defold-112-and-wgpu-2d-ergonomics-for-roc-arcade.md)
