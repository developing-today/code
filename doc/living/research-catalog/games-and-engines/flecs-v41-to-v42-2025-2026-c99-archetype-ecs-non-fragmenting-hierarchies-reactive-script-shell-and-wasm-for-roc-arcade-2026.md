# Flecs `v4.1` → `v4.2` (2025–2026): C99 Archetype ECS, Non-Fragmenting Hierarchies, Reactive Flecs Script, Flecs Shell, and Non-Emscripten Wasm for `ROC Arcade`

- **Lane**: Research Library Lane 1 — Games & Engines
- **Status**: Living research note (strictly additive)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary Sources**:
  - [`SanderMertens/flecs` GitHub repository & releases (`v4.1.2` → `v4.2.0`, Nov 3, 2026)](https://github.com/SanderMertens/flecs/releases)
  - [Sander Mertens — "Flecs 4.2 is out!" (Nov 3, 2026)](https://ajmmertens.medium.com/flecs-4-2-is-out-09435e80fdd1)
  - [Flecs Official Documentation — Hierarchies Manual (`ChildOf` vs. `Parent` storage)](https://www.flecs.dev/flecs/HierarchiesManual.html)
  - [Flecs Official Documentation — Flecs Script](https://www.flecs.dev/flecs/FlecsScript.html)
  - [Flecs Official Documentation — Flecs Shell](https://www.flecs.dev/flecs/FlecsShell.html) and [Flecs Remote API](https://www.flecs.dev/flecs/FlecsRemoteApi.html)
  - [Rust bindings (`Indra-db/Flecs-Rust` / `flecs_ecs`)](https://github.com/Indra-db/Flecs-Rust) and [Zig bindings (`zig-gamedev/zflecs`)](https://github.com/zig-gamedev/zflecs/issues)

## 1. Executive Framing: Why Flecs `v4.2` Matters for `ROC Arcade`

Most modern ECS comparisons in our catalog center on Rust-native `bevy_ecs`, which excels inside a pure-Rust host but couples tightly to Rust generics, trait bounds, and compile-time schedules. **Flecs** (MIT-licensed, written in portable C99 with an optional C++17 wrapper and official/community bindings for Rust via `flecs_ecs`, Zig via `zflecs`, C# via `Flecs.NET`, and LuaJIT) occupies a distinct architectural niche directly relevant to **Roc + C/Zig/Rust host boundaries** in `ROC Arcade`:

- **Single-header/amalgamated C99 ABI**: Trivially callable across Roc platform host boundaries, Zig (`zflecs`), and Rust (`flecs_ecs`) without C++ name mangling or Rust ABI instability.
- **2026 `v4.1.5` → `v4.2.0` Architectural Leap (Mar–Nov 2026)**: Rather than growing a monolith, `v4.2.0` (Nov 3, 2026) shrank the ECS core by **20%** (moving extra capabilities behind opt-in addon flags) while adding three game-changing features for arcade hosts and agent-driven playtesting:
  1. **Non-fragmenting hierarchy storage** (`Parent` / `DontFragment` storage) delivering an order-of-magnitude memory reduction and **4x faster** narrow/deep hierarchies (demonstrated at **3.5M entities** in a single scene).
  2. **Fine-grained reactive Flecs Script** with async coroutine functions and `flecs.script.input` for declarative UI and scene templates.
  3. **Flecs Shell** — a Unix-like remote command shell (`cd`, `ls`, inspect/modify/search, custom commands) exposed over Flecs Remote API / Explorer explicitly designed for developer consoles, automated testing, and **agent-based development**.

## 2. Release Evolution (`v4.1.2` → `v4.2.0`, Oct 2025 – Nov 2026)

| Release      | Verified Date | Key Architectural & Hardening Changes                                                                                                                                                                                                                                                                                                                                                        |
| :----------- | :------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v4.1.2`** | Oct 27, 2025  | C++ API raised to **C++17**; `DontFragment` storage bugfixes; new memory statistics API & Explorer dashboard.                                                                                                                                                                                                                                                                                |
| **`v4.1.4`** | Dec 12, 2025  | Improved RAM utilization (fewer component records, better reclamation via `world.shrink()`); added `ecs_get_version()`; ordered-children & nested prefab fixes.                                                                                                                                                                                                                              |
| **`v4.1.5`** | Mar 15, 2026  | Introduced non-fragmenting hierarchy storage; reduced C++ component-registration binary footprint; **1,500+ new tests** from AFL fuzzer hardening; math, Perlin noise, and vector ops in Flecs Script.                                                                                                                                                                                       |
| **`v4.1.6`** | Jun 28, 2026  | **130 bugfixes** and **500+ new test cases**; new entity range API handling ID recycling (`ecs_entity_range_new()`); optimized small-component table moves; `fopen`/`fclose` OS API hooks; VS2026 warning fixes.                                                                                                                                                                             |
| **`v4.2.0`** | Nov 3, 2026   | **20% smaller core**; open-addressing hashmap table-graph edges (**256-byte** edge footprint); fine-grained reactive Flecs Script + async functions + `flecs.script.input`; **Flecs Shell**; **explicit deferring** (`e.stage().add<T>()`); **non-Emscripten WebAssembly target detection**; `Sparse` & `DontFragment` support in `ecs_each_id`; component inheritance & C++ storage traits. |

## 3. Core Architecture & Design Trade-Offs

### 3.1 Archetype Table Graph & Non-Fragmenting Hierarchies (`ChildOf` vs. `Parent`)

Traditional archetype ECS implementations suffer from **table fragmentation** whenever relationships like `(ChildOf, parent_id)` encode each unique parent as a distinct table column. That layout is fast for **wide** hierarchies (many children sharing one parent), but explodes table count and memory for **narrow, deep** hierarchies (complex UI trees, articulated rigs, or tile/asset sub-graphs).

- **Flecs `v4.2` Dual-Mode Solution**: Retains classic `ChildOf` fragmenting tables for wide batches while adding non-fragmenting `Parent` hierarchy storage (`DontFragment`). Per Sander Mertens' `v4.2` benchmarks (vendor-reported), non-fragmenting hierarchies use **~10x less memory** and run **4x faster** on narrow hierarchies.
- **Compact Table Graph**: `v4.2` replaced fixed arrays in the table transition graph with an open-addressing hashmap covering both small and large component IDs, cutting edge footprint to **256 bytes** without regressing traversal speed.
- **Explicit Deferring**: `v4.2` makes deferred mutations explicit (`e.stage().add<Position>()` or custom stages via `world.stage()` + `s.merge()`), eliminating subtle hidden-defer bugs during system iteration and giving hosts deterministic control over command-queue flush points.

### 3.2 Reactive Flecs Script & Flecs Shell

- **Fine-Grained Reactive Templates**: Flecs Script templates (`template CheckBox { ... }`) now track value dependencies at fine granularity so updates re-evaluate only affected bindings and preserve child entity identity across rebuilds. Combined with **async functions (coroutines)**, vector literals/iteration, and `flecs.script.input`, Flecs can express HUD overlays, menus, and debug panels declaratively without native glue.
- **Flecs Shell & Remote REST API**: Built atop Flecs Script functions and accessible from Flecs Explorer or HTTP (`/shell/session/<id>/resource/<name>`), Flecs Shell exposes Unix-like navigation (`$ cd game`, `game$ ls`) plus custom commands. This turns any running arcade host into a scriptable, inspectable target for automated regression suites and agent-driven playtests.

### 3.3 Failure Modes & Operational Guardrails

1. **Observer Ordering & Hidden Coupling**: Per the official Flecs manual, observer execution order is undefined for `OnAdd`/`OnRemove` and between entities (only `OnSet` and custom events preserve order). Gameplay logic in deterministic arcade titles should live in explicit pipeline phases (`OnLoad` → `PreUpdate` → `OnUpdate` → `PostUpdate` → `OnStore`) rather than cascading observers.
2. **Rollback / Snapshot Semantics**: Unlike a flat `64 KB` WASM-4 linear memory block or a pure-value Roc state record, a Flecs `ecs_world_t` maintains internal hashmaps, component records, and staged command queues. For GGPO/GGRS rollback netcode, either keep rollback-critical simulation state in a compact flat struct / Roc value (using Flecs only for presentation, scene graph, and HUD), or serialize deterministic component columns explicitly per frame rather than `memcpy`-ing the world.
3. **FFI Ownership & Non-Copyable Types**: Crossing C99 FFI from Rust (`flecs_ecs`) or Zig (`zflecs`) requires careful lifetime management for destructors and move hooks; `v4.1.x` had several fixes around destructive-move types and `ecs_ref_t` invalidation after `world.shrink()`. Keep cross-FFI components strictly **POD (`#[repr(C)]` / `extern struct`)**.

## 4. Cross-Platform, Wasm, and Android Implications

- **Non-Emscripten Wasm (`wasm32-unknown-unknown` / WASI)**: `v4.2.0` explicitly added detection for WebAssembly targets other than Emscripten (`[core] Detect WebAssembly targets other than Emscripten`), unblocking lean Wasm builds without forcing the full Emscripten runtime when pairing Flecs with Sokol, SDL3, or `wgpu` web hosts.
- **Android & Native Portability**: Official build guides cover Android and Emscripten; `v4.1.6` also added `fopen`/`fclose` hooks to the Flecs OS API so sandboxed mobile/Wasm hosts can virtualize asset and script loading cleanly.
- **Language Bindings**:
  - **Rust**: [`Indra-db/Flecs-Rust` (`flecs_ecs`)](https://github.com/Indra-db/Flecs-Rust) (MIT) wraps the C API idiomatically; verify `v4.2` parity before locking a crate version.
  - **Zig**: [`zig-gamedev/zflecs`](https://github.com/zig-gamedev/zflecs/issues) provides a Zig build package and bindings, fitting naturally alongside `sokol-zig` or `SDL3` Zig hosts.

## 5. Concrete Relevance to `ROC Arcade`, `id`, and `Launchpad`

- **`ROC Arcade` Host Shell & Scene Graph (C99 / Zig / Rust)**:
  - Keep **game simulation rules pure in Roc** (deterministic value transitions for replay & rollback), and evaluate **Flecs `v4.2` (minimal core, addons opt-in)** as an optional C99 host-side scene graph, sprite/hierarchy manager, and live telemetry layer when building C/Zig (`sokol` / `SDL3`) hosts that cannot pull in `bevy_ecs`.
  - **Flecs Shell + Remote API** is a direct blueprint (or drop-in module) for `ROC Arcade` automated soak tests and agent-driven playtest harnesses: a test runner can query entity states, inject script commands, and capture memory telemetry over HTTP without bespoke debug RPCs.
- **Contrast with `bevy_ecs` (`0.18`–`0.20`)**:
  - Pick **`bevy_ecs`** when the host is pure Rust and wants tight `wgpu`/Bevy ecosystem integration (or `lightyear`/`bevy_ggrs`).
  - Pick **`Flecs v4.2`** when the host is C99/Zig/polyglot, needs a single stable C ABI for Roc FFI, or wants built-in live Explorer + Shell introspection and non-fragmenting UI/scene hierarchies out of the box.

## 6. Related Catalog Notes

- [Bevy 0.16 to 0.20: ECS Relationships, GPU-Driven Rendering, Solari, and Feature Collections](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
- [Bevy 0.19: BSN, Resources as Components, GPU Clustering, and `bevy_ggrs` 0.22](./bevy-019-bsn-resources-as-components-gpu-clustering-and-bevy-ggrs-022-2026.md)
- [Sokol GFX: Vulkan Resource Views, `sokol-shdc`, and Zig/Rust Arcade Hosts](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md)
- [SDL3 3.4: `SDL_GPU` API, App Callbacks, Vulkan/D3D12/Metal, and Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
- [Rapier 0.27 to 0.30: Rust Physics, `no_std`, Voxels, Enhanced Determinism, and Serde Snapshots](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
- [GGRS and Wasm Deterministic Rollback Netcode: Safe Rust GGPO, State Checksums, and Byte-Diff Desync Debugging](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)
