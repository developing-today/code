# Rerecast `0.6.1`, Polyanya `0.18.0` & Recast Navigation (2025–2026): Pure-Rust `no_std` Deterministic NavMeshes, Bevy `0.20` + Avian Integration, and Flowfields for ROC Arcade

- **Category**: Games & Engines (`research-library-lane1`)
- **Status**: Completed (2026-12-28)
- **Next Refresh**: 2027-06-28
- **Refs**: `#20785`, `#28437`
- **Primary Targets**: `developing-today/code` (ROC Arcade Catalog `#28437`, `doc/roc-arcade-program/`, Bevy `0.20` + Avian + `GGRS` rollback hosts, Wasm & Android)

## Executive Summary

Between August 2025 and November 2026, the Rust/Bevy navigation ecosystem consolidated around a **pure-Rust, C++-free, deterministic navigation stack** that eliminates the C++ FFI/ABI and cross-platform determinism hazards of wrapping upstream C++ Recast/Detour:

1. **Rerecast `v0.6.1` (Nov 12, 2026) Replaces `oxidized_navigation`**: Jan Hohenheim's pure-Rust port of Recast ([janhohenheim/rerecast](https://github.com/janhohenheim/rerecast/releases)) shipped Bevy `0.20` support (`v0.6.0` / `v0.6.1`, Rust Edition 2024, Rust `1.100` clippy clean), **`no_std`** core support, **cross-platform determinism via `libm`**, automated C++ Recast parity tests, tiled navmeshes, and first-class **`avian_rerecast`** physics collider extraction. Its predecessor `oxidized_navigation` was officially deprecated in Nov 2025 ([GitHub](https://github.com/TheGrimsey/oxidized_navigation)) in favor of `rerecast`.
2. **Polyanya `0.18.0` (Oct 27, 2026) for Compromise-Free Any-Angle Pathfinding**: Pure-Rust MIT/Apache-2.0 implementation of the Polyanya any-angle navmesh planner ([lib.rs/crates/polyanya](https://lib.rs/crates/polyanya)), supporting multi-layer overlapping 3D navmeshes (bridges, multi-story arenas), one-way layers, conditional layer traversal, per-layer costs, and Wasm Bevy demos.
3. **Composable Separation (Generation vs. Pathfinding vs. Swarm Flowfields)**: Unlike monolithic C++ Recast+Detour, the 2026 Rust stack cleanly separates **NavMesh generation** (`rerecast` / `bevy_rerecast` + `avian_rerecast`), **pathfinding/steering** (`polyanya` / `vleue_navigator` / `landmass`), and **dense crowd/RTS vector fields** (`bevy_flowfield_tiles_plugin`).

For the **ROC Arcade Program (`#28437`)**, `rerecast` (`libm` deterministic, `no_std`) + `polyanya` unlocks **100% pure-Rust, Wasm- and Android-safe, rollback-deterministic (`GGRS`) AI navigation**—letting Roc game logic consume pre-baked `.nav` assets or query deterministic host navigation services across clean ABI boundaries without dragging C++ Recast/Detour toolchains into Nix or Android NDK builds.

---

## Architecture & Pipeline Separation

### 1. Rerecast (`rerecast` + `bevy_rerecast` + `avian_rerecast`)

Rerecast faithfully ports Recast's voxelization-to-polygon pipeline into safe/idiomatic Rust ([lib.rs/crates/bevy_rerecast](https://lib.rs/crates/bevy_rerecast)):

- **Voxelization & Partitioning**: Converts input triangle meshes (`Mesh3dBackendPlugin` or `AvianBackendPlugin` static rigid-body colliders) into heightfields, filters walkable spans, and partitions regions via **Watershed**, **Monotone**, or **Layer** algorithms.
- **Dual Output Meshes**: Generates both a simplified **Polygon Mesh** (fast convex polygon graph for pathfinding) and an optional **Detail Mesh** (triangle mesh preserving vertical height fidelity on slopes and stairs).
- **Tiled & Partial Regeneration**: Supports tiled navmeshes and on-demand full or partial regeneration (`NavmeshGenerator::regenerate` emitting `NavmeshReady` triggers).
- **Live Editor Workflow (`bevy_rerecast_editor`)**: Connects to a running game (via `editor_integration` feature), extracts live level geometry, previews navmesh tweaks, and serializes `.nav` files for deterministic runtime loading.
- **Determinism & `no_std`**: Both `rerecast` and `bevy_rerecast_core` support `no_std` and cross-platform determinism via the `libm` feature (critical for deterministic lockstep/rollback replays and Wasm/native parity).

### 2. Polyanya (`polyanya 0.18.0`) vs. Detour Funnel

Traditional Recast/Detour runs A* over polygon centroids followed by string-pulling (Simple Stupid Funnel Algorithm), which can produce suboptimal detours around large polygons. **Polyanya** searches directly over visible intervals on polygon edges to find **provably optimal any-angle paths** without post-pass funnel artifacts, and supports multi-layer 3D overlap (bridges, elevators, one-way drop-offs, toggleable doors via conditional layers).

### 3. Flowfield Tiles (`bevy_flowfield_tiles_plugin`)

For arcade swarm/RTS/tower-defense genres (hundreds to thousands of enemies converging on a player or base), per-agent navmesh A* scales poorly. Sector/portal flowfields ([lib.rs/crates/bevy_flowfield_tiles_plugin](https://lib.rs/crates/bevy_flowfield_tiles_plugin)) amortize pathing into a shared 2D/3D vector field over `world_unit_size * 10` sectors, trading per-agent goal flexibility for $O(1)$ per-agent steering lookups.

---

## 2025–2026 Release & Maturity Timeline

Verified directly from [janhohenheim/rerecast/releases](https://github.com/janhohenheim/rerecast/releases) and [lib.rs/crates/polyanya](https://lib.rs/crates/polyanya):

| Project / Release            | Date                | Key Milestones & Fixes                                                                                                                                                                                                                                |
| :--------------------------- | :------------------ | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `rerecast` `v0.1.0`–`v0.3.0` | Aug–Oct 2025        | Initial MVP (`0.1.0`), compound collider fixes & simplified backend API (`0.2.0`, Bevy `0.16`), Bevy `0.17` & Avian bump (`0.3.0`).                                                                                                                   |
| `oxidized_navigation`        | Nov 14, 2025        | Officially deprecated in favor of `rerecast` for higher Recast fidelity and newer Bevy support.                                                                                                                                                       |
| `rerecast` `v0.4.0`          | Jan 28, 2026        | Bevy `0.18` support, `avian3d` `f32` precision fix, contour `len` vs. `capacity` bugfix (`#42`).                                                                                                                                                      |
| `rerecast` `v0.5.0`          | Aug 5, 2026         | Bevy `0.19` and Avian `0.6` support.                                                                                                                                                                                                                  |
| `polyanya` `0.18.0`          | Oct 27, 2026        | Latest 2026 release (40 releases total, MIT/Apache-2.0); multi-layer 3D navmeshes, conditional/one-way layers, Wasm Bevy demos.                                                                                                                       |
| `rerecast` `v0.6.0`–`v0.6.1` | Oct 26–Nov 12, 2026 | Bevy `0.20` (`0.6.0`), Rust `1.100` clippy fix (`#73`), contour hole bridging + jitter `usize` overflow fix (`#72`), skip unmerged holes instead of aborting (`#74`), tiled navmesh triangulation fix (`#62`), missing region truncation fix (`#75`). |

---

## Comparison: Rerecast + Polyanya vs. C++ Recast/Detour vs. Flowfield Tiles

| Dimension                  | Rerecast `0.6.1` + Polyanya `0.18.0`        | Upstream C++ Recast & Detour (`1.6.0+`)                    | Flowfield Tiles (`bevy_flowfield_tiles_plugin`) |
| :------------------------- | :------------------------------------------ | :--------------------------------------------------------- | :---------------------------------------------- |
| Language & ABI             | Pure Rust (`no_std` core, MIT/Apache-2.0)   | C++ (zlib); requires FFI/C-ABI wrapper for Rust/Roc        | Pure Rust (Bevy plugin)                         |
| Cross-platform determinism | **Yes** (`libm` feature)                    | Compiler/platform FP variance across MSVC/GCC/Clang        | Grid-deterministic (watch float tie-breaks)     |
| Path optimality            | Optimal any-angle (Polyanya)                | Suboptimal polygon A* + funnel smoothing (Detour)          | Grid-aligned vector field (ideal for crowds)    |
| Dynamic crowds / avoidance | Pair with `landmass` or local steering      | Built-in `DetourCrowd` (RVO/velocity obstacles)            | Native shared-goal crowd flow                   |
| Wasm & Android packaging   | Zero C++ toolchain; single `cargo` build    | Requires Emscripten/Android NDK C++ build & 16 KB ELF care | Zero C++ toolchain                              |
| Best ROC Arcade genres     | 3D/2.5D action, stealth, dungeon, isometric | Legacy C++/Godot/Unreal engines                            | Horde shooters, tower defense, RTS swarms       |

Distinction between verified facts and open gaps:

- **Verified facts**: `rerecast` `v0.6.1` Bevy `0.20` compatibility, `no_std` + `libm` determinism, `avian_rerecast` backend, `v0.6.1` hole-bridging/tiling bugfixes, `oxidized_navigation` deprecation, and `polyanya` `0.18.0` multi-layer support.
- **Verified limitations / open gaps**: `rerecast` currently provides only `avian_rerecast` as a built-in physics backend (Rapier requires a custom backend adapter); `polyanya` documents remaining optimization gaps (collinear optimization, triangle optimization, slim search nodes near vertices, and start/end node lookup cost); neither `rerecast` nor `polyanya` ships a drop-in replacement for `DetourCrowd`'s built-in multi-agent local avoidance without pairing with `landmass` or custom steering.

---

## Failure Modes & Cross-Platform / Wasm / Android Implications

1. **Tiled NavMesh Edge & Hole Bugs**: Prior to `v0.6.1`, unmerged contour holes could abort generation and tiled navmesh triangulation had vertex-removal bugs (`#62`, `#72`, `#74`). Always pin **`rerecast >= 0.6.1`**.
2. **Rollback Netcode (`GGRS`) Determinism**: Never run `rerecast` with host-`std` `f32` transcendental math across mixed x86/ARM/Wasm peers; enable the `libm` feature and prefer **pre-baked `.nav` assets** loaded identically by all peers during matches, reserving runtime partial tile regeneration for single-player or deterministic fixed-step server-authoritative games.
3. **Wasm & Android (`id` / ROC Arcade)**: Because `rerecast` and `polyanya` are 100% pure Rust with no C++ STL dependencies, they compile directly to `wasm32-unknown-unknown` and `aarch64-linux-android` without NDK C++ ABI mismatches or 16 KB ELF alignment pitfalls from third-party `.so` libraries.
4. **Actor Tunneling on Flowfields**: On grid flowfields, physics impulses or knockback can push an actor outside grid bounds or into an unrouted sector; games must explicitly clamp/re-project out-of-bounds actors onto the nearest valid sector.

---

## Concrete Relevance & Recommendations for ROC Arcade (`#28437`)

1. **Standardize 3D/2.5D Arcade NavMesh Generation on `rerecast >= 0.6.1` (`libm` enabled)**:
   - Pair with `avian_rerecast` in Bevy `0.20` hosts so navigation geometry matches physics colliders automatically without maintaining duplicate obstacle meshes.
   - Pre-bake `.nav` files via `bevy_rerecast_editor` during level authoring so runtime startup on Wasm/Android is instant and bit-identical across rollback peers.
2. **Use `polyanya >= 0.18.0` for Single/Small-Group Any-Angle Pathing & Flowfields for Horde Modes**:
   - Use `polyanya` for smart enemy pursuit, stealth patrol, and multi-floor bridges/ramps; use a deterministic integer/fixed-point 2D flowfield for bullet-heaven/horde arcade titles where hundreds of enemies share one target.
3. **Clean Roc Host ABI Boundary**:
   - Expose path queries to Roc gameplay modules as a small value-oriented host effect (`find_path(nav_handle, start_xyz, goal_xyz) -> List Waypoint`), keeping `rerecast`/`polyanya` spatial acceleration structures inside the Rust host while Roc owns deterministic AI state transitions.

---

## Cross-Links & Related Catalog Entries

- [Avian Physics 0.4–0.8 (2025–2026): ECS-Native Bevy 0.20, OBVHs, CCD Rework & Rapier Trade-offs](./avian-physics-04-to-08-2025-2026-ecs-native-bevy-020-obvhs-ccd-rework-and-rapier-tradeoffs-2026.md)
- [Bevy 0.16–0.20: ECS Relationships, GPU-Driven Rendering, Solari & Feature Collections](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
- [Bevy 0.19: BSN, Resources-as-Components, GPU Clustering & `bevy_ggrs` 0.22](./bevy-019-bsn-resources-as-components-gpu-clustering-and-bevy-ggrs-022-2026.md)
- [Bevy 0.20 2D Feature Collection vs. SDL3 for ROC Arcade](./bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade.md)
- [Box3D C17 Deterministic Physics & Godot 4.6–4.7 GDExtension Packaging](./box3d-c17-deterministic-physics-and-godot-46-47-gdextension-packaging-2026.md)
- [Dear ImGui 1.92–1.93 & `dear-imgui-rs` vs. `egui` 0.38 for ROC Arcade](./dear-imgui-192-to-193-2025-2026-dynamic-fonts-imtexturedata-imdrawlist-rework-implot-10-sdl3-gpu-and-dear-imgui-rs-022-vs-egui-038-for-roc-arcade-2026.md)

## Primary References

- [janhohenheim/rerecast — GitHub Releases (`v0.1.0`–`v0.6.1`)](https://github.com/janhohenheim/rerecast/releases)
- [`bevy_rerecast` Crate Documentation & Feature Matrix (Lib.rs)](https://lib.rs/crates/bevy_rerecast)
- [`polyanya` `0.18.0` Crate Overview & Multi-Layer NavMesh Docs (Lib.rs)](https://lib.rs/crates/polyanya)
- [TheGrimsey/oxidized_navigation — Deprecation Notice in Favor of Rerecast](https://github.com/TheGrimsey/oxidized_navigation)
- [`bevy_flowfield_tiles_plugin` Crate Documentation (Lib.rs)](https://lib.rs/crates/bevy_flowfield_tiles_plugin)
- [recastnavigation/recastnavigation — Upstream C++ Recast & Detour](https://github.com/recastnavigation/recastnavigation/issues)
