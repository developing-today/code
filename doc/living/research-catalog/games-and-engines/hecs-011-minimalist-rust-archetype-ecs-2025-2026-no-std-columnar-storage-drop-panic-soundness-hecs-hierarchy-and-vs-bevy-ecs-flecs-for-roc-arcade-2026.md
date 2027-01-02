# `hecs` (`0.11.1`, 2025–2026): Minimalist `no_std` Rust Archetype ECS, Columnar Traversals, `Drop`-Panic Soundness & `hecs-hierarchy` vs. `bevy_ecs` `0.20` and `Flecs` for ROC Arcade

- **Category:** Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Lane / Series:** Research Library Lane 1 — `research-library-lane1-b252-v1`
- **Researched:** 2027-01-02 (covers `hecs` `0.11.1` / `Ralith/hecs` `master` and Dec 2026 Rust ECS lab benchmarks)
- **Tracking:** `Refs #20785`, `#28437`

## Executive Summary

[`hecs`](https://github.com/Ralith/hecs) (dual-licensed Apache-2.0 / MIT; [`v0.11.1` on Docs.rs](https://docs.rs/hecs/latest/hecs/?search=Query); 833k+ crates.io downloads per [Are We Game Yet?](https://arewegameyet.rs/ecosystem/ecs/)) is a `#![no_std]`-compatible (`alloc`) minimalist **archetypal Entity-Component-System (ECS)** library in Rust. Its defining architectural stance is explicit restraint: _"It is a library, not a framework."_ Instead of prescribing a `Schedule`, `App` builder, or dependency-injected system traits like `bevy_ecs`, `hecs` exposes a single `World` container queried directly from ordinary Rust `for` loops.

For **ROC Arcade (`#28437`)** and lightweight `macroquad`/`ggez`/custom Wasm + Android game hosts, `hecs` offers columnar cache locality and zero-scheduler overhead with a fraction of `bevy_ecs`'s compile-time and binary-size footprint—while keeping deterministic single-threaded execution order trivial to reason about for rollback netplay and replay harnesses.

## Architecture & Design Priorities

The [`hecs` crate documentation](https://docs.rs/hecs) ranks its four engineering goals in strict priority order: (1) **fast traversals**, (2) **simple interface**, (3) **small dependency closure**, and (4) **exclusion of externally-implementable functionality**:

- **Columnar Archetype Storage:** Entities sharing an identical set of component types are grouped into a single **archetype**, where each component type occupies a dense, contiguous typed array. Queries iterate only over matching archetypes, streaming contiguous columns straight into CPU caches without per-entity sparse indirection.
- **Zero-Boilerplate Blanket `Component`:** Any `Send + Sync + 'static` Rust type is automatically a valid component—no `#[derive(Component)]` macro or global registration table is required. `Bundle`, `DynamicBundle`, `DynamicBundleClone`, and `Query` derive macros cover composite spawns and structured queries, alongside `With<Q, R>`, `Without<Q, R>`, `Or<L, R>`, `bundle_satisfies_query`, and `PreparedQueryIter` / `Batch::fold`.
- **`#![no_std]` + `alloc` Core:** Because `hecs` gates `std` behind a feature flag ([`crates.io/crates/hecs`](https://crates.io/crates/hecs/0.3.0/code)), it compiles cleanly to `wasm32-unknown-unknown`, `wasm32-wasip2`, and embedded/handheld Rust targets without dragging in OS threading or reflection runtimes.
- **Composable External Crates (`hecs-hierarchy`):** Rather than baking scene-graph trees into `World`, [`hecs-hierarchy`](https://docs.rs/hecs-hierarchy) extends `hecs::World` via a marker-typed `Hierarchy` trait (`Parent`/`Child` circular linked lists, `DepthFirstIterator`, `BreadthFirstIterator`, `AncestorIter`, `TreeBuilder`), allowing one entity to participate in multiple independent hierarchies simultaneously.
- **Late-2026 Unsafe-Storage Soundness Fix:** Archetypal ECS implementations rely heavily on type-erased `unsafe` memory blocks. Recent upstream work in [`Ralith/hecs`](https://github.com/Ralith/hecs) fixed **double-drop UB hazards when a component's `Drop` implementation panics**, reinforcing why reusing a battle-tested archetype store beats hand-rolling `unsafe` columnar storage.

## 2026 Benchmarks & Build-Cost Trade-Offs

In a [December 8, 2026 Linux benchmark lab](https://tech.naja.io/blog/rust-game-dev-revolution.html) (4 vCPU Intel Xeon 2.3 GHz, Rust `1.97`–`1.100.1`, comparing lived-in heap `Box<dyn>`, `Vec<T>`, SoA, `hecs`, and `bevy_ecs` `0.20.1`):

- **Memory layout dominates:** Scattered `Box<dyn>` objects on a lived-in heap break the 60 FPS (`16.7 ms`) budget at 100,000 entities and run **`6.6x` slower** than contiguous SoA at 1,000,000 entities.
- **Contiguous parity & scheduler tax:** `Vec<T>`, SoA, `hecs`, and single-threaded `bevy_ecs` cluster within **`25%`** of one another across entity counts. At smaller scales (e.g., 10,000 entities), `bevy_ecs` pays a fixed **`~0.08 ms/frame`** scheduler overhead that `hecs` and plain `Vec` avoid.
- **Parallel scaling vs. build weight:** `bevy_ecs`'s `par_iter_mut` delivers a `1.8x` speedup on 4 cores at 1,000,000 entities (Amdahl-limited by serial reduction), but full Bevy `0.20.1` carried a **16-minute cold build, `7.8 GB` build directory, and `1.96 GB` debug binary**—whereas `hecs` keeps incremental builds and Wasm artifacts tiny.

## Comparison Against Lane 1 ECS Options

| ECS Library                 | Language / Storage              | Scheduler / Change Detection                                   | `no_std` / Wasm Fit                                  | Dynamic Script Components                      | Best Fit for ROC Arcade                                                           |
| :-------------------------- | :------------------------------ | :------------------------------------------------------------- | :--------------------------------------------------- | :--------------------------------------------- | :-------------------------------------------------------------------------------- |
| **`hecs` (`0.11.1`)**       | Rust / Archetype (columnar)     | None (plain Rust loops)                                        | **Excellent** (`#![no_std]` + `alloc`, tiny closure) | Limited (`'static` Rust types)                 | Small/mid-scale deterministic Rust/Wasm/Android arcade hosts (`macroquad`/`ggez`) |
| **`bevy_ecs` (`0.20.1`)**   | Rust / Archetype + SparseSet    | Parallel `Schedule` + change detection (`~0.08 ms` fixed cost) | Good (heavier dep graph)                             | Dynamic components supported                   | Large multi-system 3D/simulation games needing parallel schedules                 |
| **`Flecs` (`v4.1`–`v4.2`)** | C99 / Archetype + Relationships | Built-in pipeline, observers, non-fragmenting hierarchies      | Good (C99 -> Wasm/FFI)                               | **Native** (runtime reflection & script shell) | Cross-language C-ABI / Roc-platform-host ECS with runtime schema                  |
| **`shipyard` (`0.11.5`)**   | Rust / SparseSet                | Workload scheduler + views                                     | Good                                                 | Static Rust types                              | Frequent component add/remove workloads where archetype moves hurt                |
| **Plain `Vec<T>` / SoA**    | Rust / Direct arrays            | None                                                           | **Zero deps**                                        | N/A                                            | Arcade games with `<10` fixed entity types (as `hecs` README itself recommends)   |

## Failure Modes & Limitations

1. **`'static` type barrier for runtime scripting:** Because `hecs` requires `Send + Sync + 'static` Rust types, external scripts (Roc/Lua/Wasm mods) cannot define arbitrary new Rust component types at runtime without wrapping opaque dynamic maps/blobs ([DEV Community analysis, Dec 10, 2026](https://dev.to/clyh/woah-another-ecs-system-42c1)).
2. **Archetype fragmentation on high-churn tags:** Rapidly adding/removing marker components moves entities across archetypes (copying all their components); games with heavy transient state-machine tags should prefer enum fields inside a component or a SparseSet ECS (`shipyard`).
3. **No built-in change detection or automatic serialization:** Save-state snapshots for rollback netplay require explicitly serializing known component types (e.g., via `hecs`'s optional `serde` row/column serializers) and maintaining deterministic iteration ordering.

## Concrete Relevance to ROC Arcade (`#28437`)

- **Default Rust-host ECS for lightweight arcade prototypes:** When a ROC Arcade game host outgrows plain `Vec<T>` / SoA structs (e.g., 10+ composable entity traits) but does not want Bevy's multi-gigabyte debug builds or scheduler overhead, `hecs` `0.11.1` + `rapier` (`no_std`, enhanced determinism) provides a clean, fast, `#![no_std]`-friendly foundation.
- **Explicit deterministic tick order:** Because `hecs` has no implicit parallel scheduler, calling systems sequentially in a fixed Rust `tick()` function eliminates non-deterministic system ordering bugs out of the box—pairing cleanly with BLAKE3 state-hash verification and `GGRS` rollback.

## Related Research Catalog Entries

- [`Flecs` `v4.1`–`v4.2` (2025–2026): C99 Archetype ECS, Non-Fragmenting Hierarchies, Reactive Script Shell & Wasm](./flecs-v41-to-v42-2025-2026-c99-archetype-ecs-non-fragmenting-hierarchies-reactive-script-shell-and-wasm-for-roc-arcade-2026.md)
- [`macroquad` `0.4.16` & `miniquad` `0.4.11` (2025–2026): Minimalist Rust Wasm/Android Host & Soundness Trade-Offs](./macroquad-0416-and-miniquad-0411-2025-2026-minimalist-rust-wasm-android-host-and-soundness-tradeoffs-2026.md)
- [`ggez` `0.9.3`–`0.10.0` (Oct 2026): Pure-Rust LÖVE-Inspired 2D Framework (`wgpu` 29, `winit` 30) vs. `macroquad`, Bevy `0.20` & Fyrox `1.0`](./ggez-093-to-0100-oct-2026-pure-rust-love-inspired-2d-framework-wgpu-29-winit-30-zip-vfs-and-vs-macroquad-bevy-020-fyrox-10-for-roc-arcade-2026.md)
- [Fyrox `1.0` vs. Bevy `0.20` and Godot `4.7` for ROC Arcade Tools](./fyrox-10-vs-bevy-020-and-godot-47-for-roc-arcade-tools.md)
- [Rapier `0.27`–`0.30` (2025–2026): Rust Physics, `no_std`, Voxels, Enhanced Determinism, `serde` Snapshots & `bevy_rapier` Archival](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
- [Veloren `0.17`–`0.18` (Jan 2026): Pure-Rust Voxel RPG, `specs` ECS, `wgpu`, Headless Client/Server & Wasm Plugin Tarballs](./veloren-017-to-018-jan-2026-pure-rust-voxel-rpg-specs-ecs-wgpu-headless-client-server-wasm-plugin-tar-airshipper-and-gplv3-boundary-for-roc-arcade-2026.md)
