---
title: "Bevy 0.19–0.20 BSN & ECS Relations vs. ROC Arcade Host"
lane: "games-and-engines"
batch: "lane1-b062"
status: "r2"
date: "2026-12-29"
refs:
  - "#20785"
  - "#28437"
---

# Bevy 0.19–0.20 BSN & ECS Relations vs. ROC Arcade Host

> **Status**: `r2` promoted research article (expanded from `r1` starter draft seeded by [Bevy 0.18 to 0.20 (Jan–Oct 2026) Refresh](./bevy-018-to-019-2026-bsn-scenes-webgpu-and-ecs-relations-refresh-2026.md) and [Fyrox 1.0 vs Bevy 0.20 & Godot 4.7 for ROC Arcade Tools](./fyrox-10-vs-bevy-020-and-godot-47-for-roc-arcade-tools.md)).

## Executive Assessment

**Bevy `0.20`** (building directly on `0.19`'s foundational releases) crosses the practical threshold to serve as the **reference desktop and WebGPU shell** for ROC Arcade cartridge inspection, cabinet overlays, and tooling—_with two explicit caveats_: (1) Bevy still ships **no first-party `.bsn` runtime asset loader** in `0.19` or `0.20`, so declarative cabinet overlays must live as compiled Rust `bsn!` templates until file-based loading lands; and (2) Wasm/WebGPU builds cannot use Bevy `0.20`'s mesh shaders and must rely on **UASTC load-time transcoding** (`compressed_image_saver_universal`) rather than desktop-only BCn.

---

## 1. Verified Primary-Source Facts

### 1.1 Bevy 0.19 Foundations (2026-06-19; 261 Contributors, 1,185 PRs)

Per the [Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/):

- **BSN Composable & Patchable Scenes (`bsn!` / `bsn_list!`)**: Introduces `Template` / `FromTemplate`, `SceneComponent` with `@props`, inline ECS Relationships (`Children [ ... ]` and custom relations like `Inventory [ ... ]`), `#EntityRef` cross-entity references, inline `on(|...|)` observers, `queue_spawn_scene` asset-dependency waiting, and `:"path.bsn"` caching. **Explicit limitation**: no first-party `.bsn` file asset loader ships in `0.19`.
- **Resources as Components & Self-Referential Relations**: Resources are unified as singleton components supporting hooks, observers, and relationships; ECS relationships add opt-in `allow_self_referential`.
- **Contiguous Query Access (`contiguous_iter_mut`)**: On a 10,000-entity benchmark, iteration dropped from `5.58 µs` to `1.87 µs` with AVX2 auto-vectorization and `1.58 µs` when bypassing change detection.
- **Render Recovery & Render Graph as Systems**: `RenderErrorHandler` introduces `RenderErrorPolicy::Recover`, `StopRendering`, and `Ignore` for `DeviceLost`, `OutOfMemory`, `Validation`, and `Internal` GPU errors (release notes warn of photosensitive flicker risk on repeated OOM recovery loops). Render graphs (`Core3d` / `Core2d`) are now expressed as ECS systems.
- **Web Tasks, UI, Settings, and Diagnostics**:
  - `web-task`: cooperative cancellation/abort flag for async tasks on Wasm.
  - `EditableText`: IME, bidirectional text, clipboard, and multiline support (explicitly missing undo/redo, placeholder text, and password masking in `0.19`).
  - `SettingsPlugin` / `SettingsGroup` (`SaveSettingsDeferred`, `SaveSettingsSync`) for persistent app configuration.
  - `DiagnosticsOverlayPlugin` for built-in runtime telemetry HUDs.
- **Rendering & Partial Bindless Performance**: Partial bindless rendering reported `+15%` frame-time improvement and `-57 MB` RAM on Apple M2 Max (Metal), `+46%` on NVIDIA 5060 Ti, and `-88 MB` VRAM on AMD Vega 8. `many_cubes` (1.6M entities) improved from `49.47 ms` to `18.77 ms` (53 FPS); `bevy_city` (55k entities) dropped from `19.3 ms` to `11.8 ms` static; GPU light clustering (`many_lights`) accelerated ~20x.

### 1.2 Bevy 0.20 Stabilization & Shell Primitives (2026-10-08; 227 Contributors, 817 PRs)

Per the [Bevy 0.20 Release Notes](https://bevy.org/news/bevy-0-20/) and [0.19 to 0.20 Migration Guide](https://bevy.org/learn/migration-guides/0-19-to-0-20/):

- **BSN Syntax Stabilization**: Requires `@` prefix on all scene references, removes `template_value`, replaces `,`/`()` list delimiters with `--`, and uses `bsn_list! {}` braces for `rustfmt` compatibility. Still no first-party `.bsn` file loader.
- **Bottom-Up `Ready` Event**: `On<Ready>` fires only after an entity and all of its descendants finish spawning—eliminating brittle initialization ordering bugs in nested UI trees.
- **Catching Panics (`#24240`)**: Routes panics in systems, commands, and observers to `FallbackErrorHandler` (defaults to re-panicking; configurable to log and continue).
- **WebGPU & Desktop Texture Compression (`#24223`)**: Adopts the `ctt` backend for BCn (`BC4`, `BC6H`, `BC7`) and all 14 ASTC block sizes (`BEVY_COMPRESSED_IMAGE_SAVER_ASTC`) with automatic full mipmap generation; moves Basis Universal **UASTC** to `compressed_image_saver_universal` for load-time WebGPU transcoding.
- **WESL Shaders (`#25088`), Mesh Shaders (`#25627`), and Unified Sprites**: Replaces Bevy's custom WGSL preprocessor with standard WESL (`wgsl-analyzer` LSP support). Adds mesh shaders (**not supported on web**). Unifies 2D/3D sprite backends and introduces `MaterialExtension2d` for custom 2D sprite shaders (ideal for CRT/scanline cabinet shaders).
- **ECS & UI Ergonomics**: Per-column change ticks (`#[component(summary_tick)]`, yielding a 132x speedup in GPU mesh extraction), `despawn_all` (`1.30x`–`1.70x` faster bulk despawn on Ryzen 9 9950X3D), weak system ordering (`chain_weak`), schedule randomization (`shuffle_seed`) for determinism testing, plus `Lazy Menu`, `Color Input`, Headless Tabs, `ThemeContext`, `BevyError::context`, and `FixedNode`.

---

## 2. Vendor & Upstream Claims vs. Unverified Benchmarks

- **Upstream claims (Bevy 0.19/0.20 release notes)**: All microbenchmarks above (`contiguous_iter_mut`, partial bindless M2 Max/5060 Ti/Vega 8, `many_cubes`, `bevy_city`, 132x summary-tick extraction, `despawn_all` 1.30x–1.70x) are upstream Bevy release-note measurements on dedicated test scenes.
- **Unverified / Speculative**: Minimal Cargo feature-collection compile times (`cargo check` / clean release) and gzipped `.wasm` bundle size of a stripped-down Bevy `0.20` ROC Arcade shell (2D sprites + UI + `SettingsPlugin` + `DiagnosticsOverlayPlugin` + `wasmi`, without 3D PBR/audio bloat) have **not** yet been measured in `developing-today/code`.

---

## 3. Answering Open Design Questions

### 3.1 Minimal Bevy 0.20 Shell Footprint (Compile Time & Wasm/WebGPU Size)

| Target               | Recommended Bevy `0.20` Feature Profile                                                             | Key Constraints                                                                            |
| -------------------- | --------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| Desktop Arcade Shell | `2d` collection + `bevy_ui` + `DiagnosticsOverlayPlugin` + `SettingsPlugin` + `MaterialExtension2d` | Disable 3D PBR, glTF, and mesh shaders to keep incremental builds fast                     |
| WebGPU Browser Shell | Same minimal 2D profile + `web-task` + `compressed_image_saver_universal` (UASTC)                   | No mesh shaders on web; run `wasm-opt -Oz` and track gzipped size budget (`< 3.5 MB` gate) |

**Decision threshold**: If a minimal Bevy `0.20` 2D+UI shell exceeds **4 MB gzipped Wasm** or **> 6 s incremental desktop rebuilds**, keep Bevy `0.20` strictly for the **desktop inspector / cabinet tool** and retain a thin direct-Canvas/WebGPU shell for instant-load browser play.

### 3.2 Isolating Cartridge-Host Panics via `FallbackErrorHandler`

- Bevy `0.20`'s panic-catching (`#24240`) lets the ROC Arcade host install a custom `FallbackErrorHandler` that intercepts panics inside cartridge-stepping systems or overlay observers, logs the `BevyError::context` trace, marks the active cartridge slot as `Faulted`, and transitions cleanly back to the arcade menu without crashing the host window.
- Combine this with Bevy `0.19`'s `RenderErrorPolicy::Recover` (guarded by a max-retry circuit breaker to avoid the release-noted OOM photosensitive flicker loop) so GPU context loss on WebGPU tabs recovers gracefully.

### 3.3 `bsn!` Scene Patching for Cabinet & Overlay Layouts

- Bevy `0.20`'s stabilized `bsn!` + `bsn_list! {}` + `@props` + `ThemeContext` + `On<Ready>` cleanly express modular arcade chrome: HUD telemetry bars (`cpu`/`memory`/`fuel` from Firefly-style runtime counters), controller remapping modals (`Lazy Menu`, Headless Tabs), and `MaterialExtension2d` CRT shader presets (`Color Input`).
- Because **no first-party `.bsn` file loader exists yet**, keep built-in cabinet themes as Rust `bsn!` templates and persist user overrides (keybindings, shader parameters, volume) through `SettingsPlugin` (`SettingsGroup`) rather than attempting runtime `.bsn` file hot-loading.

---

## 4. Concrete Relevance to Platform Architecture

- **ROC Arcade & Roc**: Use Bevy `0.20` as the **reference desktop cartridge host and inspector** (pairing `DiagnosticsOverlayPlugin` + `bsn!` HUD overlays + `MaterialExtension2d` CRT shaders + `FallbackErrorHandler` fault isolation + `shuffle_seed` schedule determinism checks) while keeping the cartridge runtime itself decoupled in a headless `wasmi` crate.
- **`id`**: Cabinet settings (`SettingsGroup`), controller profiles, and shader presets serialize cleanly as small deterministic documents syncable via `id`.
- **Launchpad**: Compile and cache the minimal Bevy `0.20` 2D shell in the Cloudflare Nix binary cache so contributors avoid cold Rust/Bevy rebuilds, and gate WebGPU builds on a strict gzipped Wasm size check.
- **Super & Fleet**: Headless cartridge verification runs in CI/Fleet without Bevy; Bevy `0.20`'s `RenderErrorHandler` and `FallbackErrorHandler` patterns inform Super's desktop workstation shell resilience.
