---
slug: love-12-vs-defold-112-and-wgpu-2d-ergonomics-for-roc-arcade
title: "Comparing LÖVE 12.0, Defold 1.12 & a Lean wgpu Host for ROC Arcade 2D Ergonomics"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md
  - defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md
  - defold-113-to-114-and-love-12-late-2026-refresh.md
  - wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md
  - wgpu-naga-host-pipeline-and-webgl2-fallback-for-roc-arcade.md
  - sdl3-gpu-vs-wgpu-for-roc-arcade-host-shell.md
---

# Comparing `LÖVE 12.0`, `Defold 1.12` & a Lean `wgpu` Host for `ROC Arcade` 2D Ergonomics

## Summary

Evaluating **`LÖVE 12.0`**, **`Defold 1.12` (and its 2026 `1.14.x` trajectory)**, and a **lean Rust `wgpu` host** side by side clarifies the exact boundary between _guest authoring ergonomics_ and _host runtime guarantees_ for **`ROC Arcade`** (`#28437`). `LÖVE 12.0` sets the gold standard for zero-boilerplate 2D callbacks (`load`/`update`/`draw`) while modernizing to Vulkan 1.0+, Metal, and compute shaders, yet its open December 2026 milestone tail exposes how fragile OS-level HiDPI scaling and mobile window lifecycles remain (`#2155`, `#2264`, `#2060`). `Defold` demonstrates that a production 2D/2.5D engine can ship a `~1.06 MB` HTML5 Wasm runtime with WebGPU, Vulkan-by-default on Linux, DX12-by-default on Windows, and content-hashed web archives—at the cost of a heavier C++/Lua scene-graph and editor-centric workflow. For `ROC Arcade`, the highest-leverage architecture borrows **`LÖVE`'s minimal callback surface** for pure Roc guest cartridges while owning a **deterministic Rust `wgpu` + `naga` host** with explicit logical-vs-physical DPI contracts and WebGPU/WebGL2 browser parity.

## Architecture & Evolution

- **`LÖVE 12.0` ("Bestest Friend", 2025–2026)**:
  - Migrated from an OpenGL-only renderer to **Vulkan 1.0+**, **Metal**, **OpenGL 3.3+**, and **OpenGL ES 3.0+** with compute shaders, raising OS floors to macOS 10.15, iOS 13.0, and Windows 7 SP1 64-bit (`github.com/love2d/love/milestone/1`).
  - Maintainer `slime` confirmed commercial Steam titles already ship on `12.0` GitHub Actions desktop nightlies, while the remaining ~10% of the milestone focuses on HiDPI scaling, RTL text (`#1942`), Box2D `2.4.2` (`#2198`), and mobile edge cases.
- **`Defold 1.12` → `1.14.2` (2025–2026)**:
  - Shipped experimental **WebGPU** in HTML5 builds alongside WebGL, orthographic camera projection modes (`Fixed`, `Auto Fit`, `Auto Cover`), dynamic Font Collections with async glyph prewarming, and Teal LSP typing in the editor (`defold.com/2026/01/02/Defold-2025-Retrospective/`).
  - By late 2026 (`1.14.2 Beta`, Nov 2026), Defold promoted **DX12 to default on Windows** (`#13407`), **Vulkan to default on Linux** (`#10159`/`#13780`), added **Android Perfetto** trace coordination (`#13834`), fixed WebGPU viewport Y-origin (`#13201`) and pipeline descriptor lifetimes (`#13743`), and fixed HTML5 left/right modifier key disambiguation (`#13745`) plus content-hash archive redownloads.
- **Lean Rust `wgpu` Host (`ROC Arcade`)**:
  - Uses pure-Rust `wgpu` + `naga` (WGSL → SPIR-V/MSL/HLSL/GLSL) to target Vulkan, Metal, DX12, WebGPU, and WebGL2 from one codebase, hosting pure functional Roc cartridges across a narrow ABI without embedding a scripting VM or heavyweight scene graph.

## Mechanics, State Models & 2D API Mapping

| Dimension                  | `LÖVE 12.0`                                                 | `Defold 1.12–1.14`                                           | Lean `wgpu` Host (`ROC Arcade`)                                            |
| :------------------------- | :---------------------------------------------------------- | :----------------------------------------------------------- | :------------------------------------------------------------------------- |
| Guest language & state     | Lua / LuaJIT mutable globals + closures                     | Lua / Teal message-passing (`go.property`, `msg.post`)       | Pure Roc immutable `Model -> Input -> (Model, Cmd)`                        |
| Primary 2D loop            | `love.load`, `love.update(dt)`, `love.draw()`               | `init(self)`, `update(self, dt)`, `on_input`, `on_message`   | Fixed-timestep `init`, `step(model, input)`, `render(model) -> DrawList`   |
| Graphics backends          | Vulkan 1.0+, Metal, GL 3.3+, GLES 3.0+                      | DX12 (Win), Vulkan (Linux/Android), Metal, WebGPU/WebGL      | Vulkan, Metal, DX12, WebGPU, WebGL2 via `wgpu` + `naga`                    |
| HiDPI coordinate contract  | Mixed logical/DPI-scale flags; active bugs `#2155`, `#2264` | Orthographic `Fixed` / `Auto Fit` / `Auto Cover` projections | Host-enforced virtual canvas (`W x H`) + explicit integer/fractional scale |
| Official Wasm / Browser    | Community Emscripten (`love.js`); not first-class           | First-class HTML5 Wasm (`~1.06 MB` baseline) + WebGPU        | First-class `wasm32-unknown-unknown` + WebGPU/WebGL2                       |
| Deterministic rollback fit | Low (GC pauses, mutable state, float `dt`)                  | Low–Medium (engine-owned physics/scene graph)                | High (pure Roc state + fixed-point/fixed-step host)                        |

### Mapping `LÖVE`'s Minimal Ergonomics onto `ROC Arcade`'s Platform API

1. **Draw-List Submission Instead of Immediate-Mode Global State**: Where `LÖVE` calls `love.graphics.draw(img, x, y)` inside `love.draw()`, a `ROC Arcade` cartridge returns a flat, typed `List DrawCmd` (sprites, tilemaps, primitives, text, camera transforms) that the `wgpu` host batches into instanced GPU draws—preserving `LÖVE`'s 10-line readability while keeping cartridges 100% pure and testable headlessly.
2. **Explicit Virtual-Resolution Projection**: Adopt `Defold`'s `Fixed` / `Auto Fit` (letterbox) / `Auto Cover` (crop) projection modes directly in the host compositor so games never read raw OS physical pixel sizes or fall into `LÖVE`'s `usedpiscale`/`highdpi` multiplication trap.
3. **Separated Input & Audio Event Queues**: Expose discrete key/gamepad edges (preserving left/right modifier keys per Defold `#13745`) and declarative audio trigger commands (`PlaySfx`, `SetMusic`) rather than exposing raw audio stream handles to guest code.

## Benchmarks, Performance & Operational Constraints

- **Web Payload & Startup**: `Defold 1.12` establishes a realistic benchmark of `~1.06 MB` compressed HTML5 Wasm for a full-featured 2D engine. A lean Rust `wgpu` host + Roc cartridge targeting WebGPU/WebGL2 should hold a strict budget (`<= 1.5 MB` brotli-compressed shell + `< 200 KB` per cartridge) to beat or match Defold on cold browser loads.
- **Shader & Pipeline Warmup**: Defold `1.14.2` notes first-frame HTML5 stalls when linking built-in bitmap font shaders on Windows browsers. `ROC Arcade`'s `wgpu` host should pre-compile its small fixed set of 2D pipelines (sprite atlas, solid primitive, SDF/bitmap text, optional CRT post-pass) during shell boot before launching any cartridge.
- **GPU Buffer Updates**: Following Defold's Vulkan buffer optimization (`#13706`), small per-frame sprite/uniform updates in the `wgpu` host should write into ring-buffered staging memory rather than allocating transient buffers per draw call.

## Design Trade-Offs & Failure Modes

- **HiDPI & Windowing Regression Surface (`LÖVE` `#2155`, `#2264`)**:
  - **Issue `#2155`**: Non-integer Windows system zoom (e.g., `125%`, `150%`) causes blurry or mis-scaled sprite rendering when logical-to-physical pixel rounding is inconsistent.
  - **Issue `#2264`**: Calling `love.window.setMode()` with `usedpiscale = false` and `highdpi = true` double-multiplies window dimensions by the DPI factor.
  - **ROC Arcade Mitigation**: Treat `#2155` and `#2264` as mandatory host regression tests. Never expose dual boolean flags (`usedpiscale` + `highdpi`); instead enforce a single `ViewportPolicy` enum (`IntegerScale`, `AspectFit`, `AspectFill`) computed solely from `winit`'s physical `SurfaceConfiguration` dimensions and `scale_factor`.
- **WebGPU Surface & Cache Pitfalls (`Defold` `#13201`, `#13743`)**:
  - Non-zero viewport origins and Y-axis orientation differ between OpenGL/WebGL and WebGPU/Vulkan; stale pipeline descriptors or unhashed cached web archives cause silent corruption after rebuilds. Content-address all cartridge bundles by BLAKE3 hash (aligning with `id` / `iroh-blobs`).
- **Abstraction Leak vs. Simplicity**: Giving Roc cartridges arbitrary WGSL shaders too early breaks portability across WebGL2 fallback targets; restrict `v1` cartridges to host-provided 2D materials and curated post-process presets.

## Cross-Platform, Wasm & Android Implications

- **Desktop (Linux/macOS/Windows)**: Native `wgpu` selects Vulkan/Metal/DX12 automatically without requiring `LÖVE`'s SDL/OpenGL fallback chain or Defold's Java/Clojure editor stack.
- **Browser / Wasm**: `LÖVE` lacks a first-class official Wasm backend, making `Defold` and `wgpu` the only viable web-first references. Targeting WebGPU with automatic WebGL2 fallback via `wgpu` covers Safari, Chrome, and Firefox while keeping identical WGSL shaders translated by `naga`.
- **Android**: `LÖVE` `#2060` (non-resizable window glitches) and `Defold` `#13834` (Android Perfetto tracing) underscore that Android surface recreation (`SurfaceLost`/`Outdated`) and frame-pacing telemetry must be first-class in `ROC Arcade`'s host shell from day one.

## Concrete Relevance to `developing-today/code`

- **Roc (`ROC Arcade` `#28437`)**: Use `LÖVE`'s minimal 3-callback mental model for cartridge authors, backed by a pure `DrawCmd` list and `Defold`-style `ViewportPolicy` (`IntegerScale`/`AspectFit`/`AspectFill`), codifying `LÖVE` `#2155` and `#2264` into the host CI test matrix.
- **`id` & `Super`**: Distribute content-addressed `ROC Arcade` Wasm cartridges and sprite/font atlases over `iroh-blobs` (solving Defold's stale-archive cache problem automatically via BLAKE3 hashes).
- **`Launchpad` & `Fleet`**: Host the thin `wgpu` web shell and cartridge catalog cleanly behind static edge caching / `Fleet` peers with zero per-game server runtime.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `LÖVE 12.0` milestone status (`90%`), minimum graphics/OS floors, and open DPI/mobile bugs (`#2155`, `#2264`, `#2060`, `#1942`) are verified from `github.com/love2d/love/milestone/1` and linked issue pages. `Defold` 2025–2026 WebGPU, Font Collections, orthographic camera modes, DX12/Vulkan defaults (`#13407`, `#10159`/`#13780`), WebGPU viewport/lifetime fixes (`#13201`, `#13743`), HTML5 modifier keys (`#13745`), and Android Perfetto (`#13834`) are verified from `defold.com` and `forum.defold.com`.
- **Vendor Claims**: `Defold`'s characterization of early WebGPU performance as "promising" and `LÖVE`'s forum reports of smooth commercial Steam releases on `12.0` nightlies reflect maintainer/community reports rather than controlled third-party benchmarks.
- **Speculation / Design Targets**: The `<= 1.5 MB` brotli shell budget and `< 200 KB` Roc cartridge target for `ROC Arcade` are engineering targets to be validated by building and measuring the `wgpu` + Roc Wasm host.

## Primary Citations

- [GitHub — `love2d/love` `12.0` Milestone](https://github.com/love2d/love/milestone/1)
- [GitHub — `love2d/love#2155`: Incorrect image scaling with system zoom on Windows](https://github.com/love2d/love/issues/2155)
- [GitHub — `love2d/love#2264`: `love.window.setMode()` multiplies DPI scale when `usedpiscale=false` and `highdpi=true`](https://github.com/love2d/love/issues/2264)
- [LÖVE Forums — `12.0` Release Timeline & Minimum Platform/Graphics Specs](https://love2d.org/forums/viewtopic.php?t=96418)
- [Defold Blog — Defold in 2025: A Year in Review (Jan 2, 2026)](https://defold.com/2026/01/02/Defold-2025-Retrospective/)
- [Defold Forum — Defold `1.14.2` Beta Release Notes (Nov 24, 2026)](https://forum.defold.com/t/defold-1-14-2-beta/83585)

## Related Research Catalog Entries

- [`LÖVE 12.0` Development Milestone (2025–2026)](love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md)
- [`Defold 1.12` (2026): `1.06 MB` Wasm HTML5 Builds, WebGPU & Font Collections](defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)
- [`Defold 1.13–1.14` & `LÖVE 12` Late-2026 Refresh](defold-113-to-114-and-love-12-late-2026-refresh.md)
- [`wgpu` & `naga` (2025–2026): Pure-Rust WebGPU/Vulkan/Metal/DX12](wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)
- [`wgpu` + `naga` Host Pipeline & WebGL2 Fallback for `ROC Arcade`](wgpu-naga-host-pipeline-and-webgl2-fallback-for-roc-arcade.md)
- [`SDL3` GPU vs. `wgpu` for `ROC Arcade` Host Shell](sdl3-gpu-vs-wgpu-for-roc-arcade-host-shell.md)
