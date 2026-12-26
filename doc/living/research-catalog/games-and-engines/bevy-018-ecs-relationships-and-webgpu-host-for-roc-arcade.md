---
slug: bevy-018-ecs-relationships-and-webgpu-host-for-roc-arcade
title: "Evaluating a Thin Bevy 0.18 wgpu/WebGPU Host Shell for ROC Arcade (#28437)"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - bevy-016-to-018-ecs-relationships-immutable-components-gpu-driven-rendering-and-webgpu-2026.md
  - bevy-018-automatic-gamepad-nav-and-feathers-for-roc-arcade-shell.md
  - bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md
  - arcade-input-to-photon-latency-budget-for-roc-arcade.md
  - defold-106mb-wasm-budget-and-engine-throttle-for-roc-arcade.md
---

# Evaluating a Thin `Bevy 0.18` `wgpu`/WebGPU Host Shell for `ROC Arcade` (`#28437`)

## Executive Summary

Using **`Bevy 0.18`** (`wgpu`/WebGPU, ECS Relationships, automatic gamepad navigation, `bevy_ggrs`) as a thin cross-platform rendering/audio/input host around pure-Roc arcade cartridges is **viable for rich desktop/native cabinets and 2.5D/3D flagship titles, but too heavy for `#28437`'s instant-load browser micro-arcade tier**. Even after stripping unused features, enabling `opt-level = "z"` + LTO, and running `wasm-opt -Oz`, a minimal 2D Bevy Wasm binary compresses to **`~2.6 MB` Brotli (`9 MB` uncompressed)**—and typical production Bevy web games land at **`5–20 MB` Brotli**—compared to `< 150 KB` for an HTML5 Canvas2D/raw-WebGL2 host or `< 800 KB` for a bare `wgpu` + `winit` shell. Furthermore, September 2026 WebGPU vs. WebGL2 benchmarks confirm that simple 2D pixel-shading workloads (including CRT scanline shaders) see minimal frame-time gain on WebGPU while still requiring a WebGL2 fallback (~`2.7 MB` shader-translator overhead) to cover the ~16% of browser page views lacking WebGPU.

**Recommendation for `#28437` ROC Arcade**: Adopt a **two-tier host strategy**—use a lightweight raw Canvas2D/WebGL2 (or bare `wgpu`/`SDL3`) shell for the 298-game instant-load web arcade catalog, and reserve a thin **`Bevy 0.18+` host shell** for native desktop/kiosk launcher shells, 3D/compute-shader showcase titles, and `bevy_ggrs` rollback prototypes.

---

## Architecture: Thin Bevy Host vs. Pure-Roc Simulation Core

Keeping game rules strictly inside pure-functional Roc (fixed-point `I32`/`I64` state, deterministic `step(state, inputs) -> (state, render_list)`) lets `Bevy 0.18` act purely as an **I/O and presentation adapter**:

- **ECS Relationships (`ChildOf`/`Children`, introduced `0.16`)**: Cleanly represent nested arcade HUD overlays, CRT bezel frames, and multi-player split-screen viewports without manual hierarchy sync bugs.
- **Immutable Components & Hooks**: Guarantee that Roc-emitted frame snapshots are ingested read-only by Bevy's render extraction stage, preventing presentation systems from mutating deterministic gameplay state.
- **Audio, Input & Netplay**: Delegates gamepad/keyboard polling (`leafwing-input-manager`), low-latency audio (`bevy_kira_audio`), and WebRTC rollback (`bevy_ggrs` + `matchbox`) to mature Bevy ecosystem crates.

### Key Question 1: Wasm Bundle Size (`Bevy 0.18` vs. Raw `wgpu` + `winit` vs. HTML5 Canvas2D)

| Host Shell Option                                               | Uncompressed Wasm | Brotli Transfer Size                   | Primary Overhead Driver                                             | Best Fit in `#28437`                                         |
| :-------------------------------------------------------------- | :---------------- | :------------------------------------- | :------------------------------------------------------------------ | :----------------------------------------------------------- |
| **Bevy 2D (Default Features)**                                  | `~31 MB`          | `~8–10 MB`                             | Full 3D PBR, glTF, audio, reflection, `wgpu` + Naga                 | Never ship default features to web                           |
| **Bevy 2D (Stripped + `opt-level="z"` + LTO + `wasm-opt -Oz`)** | `~9 MB`           | **`~2.6 MB`** (`5–20 MB` typical prod) | ECS scheduler, `wgpu` HAL, Naga WGSL↔GLSL translators, asset server | Flagship 2.5D/3D web titles & shared desktop/web launcher    |
| **Bare `wgpu` + `winit` (No ECS)**                              | `~2.5–4.0 MB`     | `~0.8–1.4 MB`                          | `wgpu` WebGPU/WebGL2 abstraction + Naga shader translator           | Custom WGSL/CRT shader host without Bevy minor-version churn |
| **HTML5 Canvas2D / Raw WebGL2 JS Shim + Pure Roc Wasm**         | `< 0.5 MB`        | **`< 0.15 MB`**                        | Zero engine runtime; browser-native 2D/WebGL2                       | 298-game instant-load ROC Arcade web catalog                 |

### Key Question 2: CRT Shader & Input-to-Photon Latency (WebGPU vs. WebGL2 Fallback)

1. **Browser Reach (Late 2026)**: Safari 26 (Sep 2025) shipped WebGPU across macOS, iOS, and iPadOS, ending the single-browser holdout. However, August 2026 `caniuse` tracking still places full WebGPU support at **`83.99%`** of page views versus **`> 96%`** for WebGL2. Any public ROC Arcade host **must ship WebGPU-first with automatic WebGL2 fallback**—never WebGPU-only.
2. **Frame-Time & CRT Shader Reality**:
   - In `csarko.sh`'s September 2026 WebGPU vs. WebGL2 benchmark, WebGPU saved **`1.3–1.5 ms`** per frame at native resolution and **`9.93 ms`** at 4× pixel density on CPU-bound/high-draw-call scenes, at the cost of maintaining a WebGL2 fallback, WGSL portability fixes, and `2.7 MB` of shader translators.
   - Crucially, **per-pixel fragment shading cost is identical across WebGPU and WebGL2**: a full-screen 2D arcade quad running a CRT phosphor/scanline/curvature fragment shader executes the exact same GPU pixel math on both APIs. When the frame is GPU-pixel-bound (or a trivial single-quad 2D blit), WebGPU reduces main-thread CPU overhead slightly but does **not** automatically cut input-to-photon latency over WebGL2.
3. **Where Input-to-Photon Latency Actually Lives in Browsers**:
   - Browser compositor triple-buffering (`requestAnimationFrame` vs. display VSync) adds `1–2` frames (`16.7–33.3 ms` at 60 Hz) regardless of WebGPU vs. WebGL2.
   - To minimize latency in a Bevy `0.18` web host: sample gamepad/keyboard input as late as possible inside `PreUpdate`, avoid multi-pass post-processing chains unless GPU frame time stays `< 4 ms`, pause simulation cleanly on `visibilitychange` (preventing throttled-tab timer jumps), and unlock Web Audio via an explicit click-to-play gate.

---

## History, Evolution & Ecosystem Trajectory

- **`Bevy 0.16` (Apr 24, 2025) → `0.17` (Sep 30, 2025) → `0.18` (Jan 13, 2026)**: Added ECS Relationships (`ChildOf`/`Children`), Immutable Components, GPU-driven 3D rendering, `no_std` ECS, Cargo Feature Collections (`2D`/`3D`/`UI`), and automatic 8-direction gamepad UI navigation.
- **Wasm WebGPU Maturation (2025–2026)**: `wgpu` matured dual WebGPU + WebGL2 targeting across Chrome, Firefox, and Safari 26, making Bevy the smallest-bundle mainstream Rust game engine (`5–20 MB` Brotli vs. Godot 4's `10–35 MB` and Unity WebGL's `15–60 MB`).

---

## Trade-Offs, Failure Modes & Operational Risks

| Risk                                     | Mechanism                                                                                          | Mitigation                                                                                                           |
| :--------------------------------------- | :------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------- |
| **Breaking Minor Releases**              | Bevy ships breaking API changes every ~3–4 months (`0.16` → `0.18` → `0.20`)                       | Pin exact Bevy minor version per host branch; keep all game logic in pure Roc so host upgrades never touch 298 games |
| **`wasm-bindgen` Version Mismatch**      | Mismatched `wasm-bindgen-cli` vs. `Cargo.lock` breaks web CI builds                                | Pin `wasm-bindgen-cli` and `wasm-opt` in `developing-today/code`'s Nix flake                                         |
| **Single-Threaded Wasm & Audio Lock**    | Browser Wasm runs Bevy single-threaded (threads require COOP/COEP headers); Web Audio starts muted | Design host for single-threaded 60 Hz budgets; require click/button-press to unlock audio                            |
| **WebGPU-Only Crash on ~16% of Clients** | Older GPUs, Linux driver blocklists, or enterprise browsers lack WebGPU                            | Always compile with `webgl2` fallback enabled and verify both paths in headless/real-device tests                    |

---

## Cross-Platform, Wasm & Android Implications

- **Native Desktop (`Linux` / `macOS` / `Windows`)**: `Bevy 0.18` + `wgpu` (Vulkan/Metal/D3D12) shines as a zero-overhead native arcade cabinet host with native CRT shaders and `< 1` frame input latency.
- **Browser (`wasm32`)**: Acceptable (`2.6 MB` Brotli floor) for showcase games, but noticeably heavier than pure Canvas2D/WebGL2 for instant-click casual arcade browsing.
- **Android (`arm64-v8a`)**: Supported via `wgpu` Vulkan/GLES, but requires `16 KB` ELF page-size alignment (`NDK r28+`) and explicit touch-control overlays plus thermal testing on mid-range phones.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Release Notes & Benchmarks)

- `Bevy 0.16` (Apr 24, 2025), `0.17` (Sep 30, 2025), and `0.18` (Jan 13, 2026) introduced ECS Relationships (`ChildOf`/`Children`), Immutable Components, `no_std` ECS, Cargo Feature Collections, and automatic gamepad UI navigation ([Bevy `0.16` Release Notes](https://bevy.org/news/bevy-0-16/), [Bevy News Index](https://bevy.org/news/)).
- A stripped 2D Bevy Wasm build shrinks from `31 MB` (default features) → `14 MB` (unused features off) → `9 MB` (`opt-level="z"` + LTO + `wasm-opt -Oz`) → `2.6 MB` Brotli on the wire ([Building a Game with Bevy for the Web](http://www.webassembly-wasm.com/production-wasm-workloads-and-deployment/graphics-games-and-simulation/building-a-game-with-bevy-for-the-web/)); production Bevy Wasm games average `5–20 MB` Brotli vs. `10–35 MB` for Godot 4 and `15–60 MB` for Unity WebGL ([WebAssembly Game Engines Guide](https://simplified.media/guides/wasm-game-engines)).
- Safari 26 (Sep 2025) brought WebGPU cross-browser; August 2026 reach stood at `83.99%` for WebGPU vs. `> 96%` for WebGL2 ([Meb Games WebGPU vs. WebGL2](https://mebgames.com/blog/webgpu-vs-webgl2-web-games)).
- `csarko.sh` (Sep 27, 2026) measured WebGPU `1.3–1.5 ms` faster at native resolution and `9.93 ms` faster at 4× pixels, with `2.7 MB` of shader translators and identical per-pixel fragment shading cost on GPU-bound scenes ([WebGPU vs. WebGL2 Research](https://csarko.sh/research/webgpu-vs-webgl2)).

### Vendor Claims

- Bevy ecosystem guides position Bevy as the smallest-bundle production Rust game engine for browser-first multiplayer originals ([WebAssembly Game Engines Guide](https://simplified.media/guides/wasm-game-engines)).

### Speculation & Open Engineering Questions

- **Exact `#28437` CRT Shader Budget on Mid-Range Android WebGL2**: Whether a multi-tap phosphor bloom + curvature CRT shader stays under `4 ms` on mid-range Android WebGL2 browsers should be profiled on real hardware before enabling CRT post-processing by default.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **Roc (`#28437` ROC Arcade)**: Keep the Roc-to-host ABI strictly decoupled (pure command buffer / frame list) so the same 298 Roc cartridges run on a `< 150 KB` Canvas2D/WebGL2 web host _and_ an optional native `Bevy 0.18+` cabinet/desktop host.
- **Launchpad**: Enforce a Wasm Brotli size gate (`<= 3 MB` for Bevy showcase hosts; `<= 250 KB` for lightweight web arcade hosts) and pin `wasm-bindgen-cli`/`wasm-opt` in Nix CI.
- **`id` & Super**: Embed instant-load lightweight web arcade cartridges directly inside `id` rooms without forcing a multi-megabyte Bevy download on mobile links.
- **Fleet**: Serves `.wasm` with `application/wasm`, long-lived immutable cache headers, and pre-compressed Brotli (`.wasm.br`).

---

## Bidirectional Cross-Links

- [`Bevy` `0.16`–`0.18`: ECS Relationships, Immutable Components, `no_std`, GPU-Driven Rendering & WebGPU (2026)](bevy-016-to-018-ecs-relationships-immutable-components-gpu-driven-rendering-and-webgpu-2026.md)
- [`Bevy 0.18` Automatic Gamepad Nav & Feathers for ROC Arcade Shell](bevy-018-automatic-gamepad-nav-and-feathers-for-roc-arcade-shell.md)
- [`Bevy 0.20` `2D` Feature Collection & `subsecond` Hotpatching for `#28437` ROC Host](bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host.md)
- [Arcade Input-to-Photon Latency Budget for ROC Arcade](arcade-input-to-photon-latency-budget-for-roc-arcade.md)
- [Defold `1.06 MB` Wasm Budget & Engine Throttle for ROC Arcade](defold-106mb-wasm-budget-and-engine-throttle-for-roc-arcade.md)

## Primary Citations

- [Bevy Engine — `Bevy 0.16` Release Notes (Apr 24, 2025)](https://bevy.org/news/bevy-0-16/)
- [Bevy Engine — Official News Index (`0.16`–`0.18`)](https://bevy.org/news/)
- [WebAssembly (Wasm) — Building a Game with Bevy for the Web (`31 MB -> 2.6 MB` Brotli)](http://www.webassembly-wasm.com/production-wasm-workloads-and-deployment/graphics-games-and-simulation/building-a-game-with-bevy-for-the-web/)
- [Simplified Media — WebAssembly Game Engines Bundle Comparison (May 5, 2026)](https://simplified.media/guides/wasm-game-engines)
- [Meb Games — WebGPU vs. WebGL2 Browser Support & Performance (Dec 8, 2026)](https://mebgames.com/blog/webgpu-vs-webgl2-web-games)
- [csarko.sh — WebGPU vs. WebGL2: What Changes and What Does Not (Sep 27, 2026)](https://csarko.sh/research/webgpu-vs-webgl2)
