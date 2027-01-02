# Rust Game Navigation in 2026: Rerecast 0.6.0, Polyanya 0.18.0, and Hierarchical Flow Fields vs. Recast/Detour for ROC Arcade

- **Category:** Games & Engines (AI Navigation, Pathfinding, Deterministic Simulation, ROC Arcade `#28437`)
- **Last Verified:** 2027-01-02
- **Primary Upstream Releases & References:**
  - `janhohenheim/rerecast` & `bevy_rerecast` `v0.6.0` (Oct 26–Nov 12, 2026, MIT/Apache-2.0) — [Rerecast GitHub Releases](https://github.com/janhohenheim/rerecast/releases), [bevy_rerecast on Lib.rs](https://lib.rs/crates/bevy_rerecast)
  - `vleue/polyanya` `v0.18.0` (Oct 27, 2026, MIT/Apache-2.0) — [Polyanya on Lib.rs](https://lib.rs/crates/polyanya)
  - `bevy_flowfield_tiles_plugin` (Hierarchical Sector/Portal Flow Fields) — [bevy_flowfield_tiles_plugin on Lib.rs](https://lib.rs/crates/bevy_flowfield_tiles_plugin)
  - Upstream C++ Reference (`recastnavigation/recastnavigation`, Zlib) — [GitHub NavMesh Ecosystem](https://github.com/topics/navmesh)

## Executive Summary

Game AI navigation in pure-Rust engines (Bevy, custom `wgpu`/Wasm arcade hosts, and deterministic lockstep simulations) has matured in late 2026 into a composable three-part stack that eliminates C++ FFI bindings to `recastnavigation` (`Recast`, `Detour`, `DetourCrowd`):

1. **NavMesh Generation — `rerecast` / `bevy_rerecast` (`v0.6.0`, Oct–Nov 2026, MIT/Apache-2.0):** Pure-Rust port of Recast supporting polygon + detail meshes, tiled navmeshes, watershed/monotone/layer partitioning, `no_std`, **`libm`-backed cross-platform determinism**, and physics-collider backends (`avian_rerecast` for Avian `0.6+` and Bevy `0.20`).
2. **Optimal Any-Angle Pathfinding — `polyanya` (`v0.18.0`, Oct 27, 2026, MIT/Apache-2.0):** Pure-Rust implementation of the Polyanya any-angle navmesh pathfinding algorithm with **multi-layer 3D overlapping meshes** (bridges, multi-floor arenas), one-way and conditional layers, per-layer traversal costs, direct `rerecast` feature integration, and Wasm support.
3. **Large-Crowd RTS / Horde Steering — Hierarchical Flow Fields (`bevy_flowfield_tiles_plugin`):** Divides the world into grid sectors (`CostField`, `IntegrationField`, `FlowField`) connected by a three-stage **Portal Graph** with 32-bit packed cost+flag cells (`INT_BITS_LOS` line-of-sight straight-line shortcut, `INT_BITS_GOAL`, portal/impassable flags), allowing hundreds or thousands of actors to share a single goal-directed vector field instead of running per-agent A* searches.

For **ROC Arcade (`#28437`)**, separating **navmesh/field baking** from **pure-data query execution** lets Roc game cartridges consume deterministic, `no_std`-friendly navigation graphs (or baked multi-layer Polyanya meshes and flow-field grids) across native desktop, Android, and Wasm without C++ toolchain friction.

## 1. `rerecast` & `bevy_rerecast` (`v0.6.0`, Oct–Nov 2026)

`rerecast` is a faithful Rust port of C++ Recast (validated by automated C++ comparison tests) using Rust 2024 edition (`MIT/Apache-2.0`, ~1K SLoC core):

- **Core Capabilities:** Generates both simplified **Polygon Meshes** (fast pathfinding graphs) and **Detail Meshes** (triangle refinement for vertical slopes and stairs), plus tiled navmesh generation with Watershed, Monotone, and Layer partitioning.
- **`no_std` & Cross-Platform Determinism:** Both `rerecast` and `bevy_rerecast_core` support `no_std` and offer a `libm` feature flag for cross-platform floating-point determinism—critical for deterministic lockstep multiplayer and reproducible replay verification.
- **Late-2026 Hardening (`v0.5.0` → `v0.6.0`, Aug–Nov 2026):**
  - Updated to **Bevy `0.20.0`** (`#63`, `#70`) and **Avian `0.6`** (`#48`) so navmeshes are built directly from physics static-collider geometry (`avian_rerecast`) rather than raw visual `Mesh3d` geometry.
  - Fixed tiled navmesh vertex removal and triangulation (`#62`), bridged contour holes into parent contours and fixed jitter `usize` overflow (`#72`), skipped unmerged holes instead of aborting (`#74`), kept rasterized spans non-empty at span height limits (`#68`), reset output counts on empty `divide_poly` (`#66`), and fixed missing region truncation (`#75`).
- **Scope Boundary:** `rerecast` covers **Recast** (navmesh generation), not **Detour** (pathfinding queries) or **DetourCrowd** (local RVO/avoidance crowd steering). It is designed to pair with a query crate such as `polyanya` or a custom graph solver.

## 2. `polyanya` (`v0.18.0`, October 27, 2026)

Standard navmesh pathfinding runs A* on polygon centers/edges and applies post-hoc string pulling (funnel algorithm), which can yield suboptimal paths on arbitrary meshes. **Polyanya** searches intervals directly across polygon edges to produce **compromise-free optimal any-angle paths** without grid discretization artifacts.

- **2026 Feature Set (`v0.18.0`, MIT/Apache-2.0):**
  - **Multi-Layer NavMeshes:** Supports overlapping 3D layers (bridges, overpasses, multi-story rooms), one-way directional layers (ledges/drop-downs), conditional enable/disable layers (locked doors/drawbridges), and per-layer traversal costs (mud/water/hazard weighting).
  - **Direct `rerecast` & Wasm Compatibility:** Ships an optional `rerecast` integration feature alongside `serde` serialization and `rstar` spatial indexing, with working Wasm demos.
- **Known Performance Edges (Documented Upstream):**
  - Can generate slightly more search nodes than the C++ reference in edge cases (while still tending to run faster overall), with open optimization targets for collinear root/interval alignment, triangle-polygon fast paths, slim search nodes near vertex intersections, and start/end polygon lookup cost.

## 3. Hierarchical Flow Fields (`CostField` / `IntegrationField` / `FlowField` + Portal Graph)

When dozens or hundreds of enemies converge on one target (tower defense, twin-stick horde shooters, RTS squads), running per-agent navmesh queries scales poorly. **Hierarchical Flow Fields** (modeled in `bevy_flowfield_tiles_plugin` after Elijah Emerson's architecture) invert the cost model:

- **Three-Layer Sector Grid:** The world is partitioned into `(column, row)` sectors, each storing a `CostField` (terrain traversal cost), `IntegrationField` (Dijkstra distance to goal), and `FlowField` (per-cell unit direction vector).
- **Three-Stage Portal Graph:** Sector boundaries expose traversable **Portals** linked via internal sector edges and external cross-sector edges, enabling fast macro-routing across large maps before computing local sector flow fields.
- **Packed 32-Bit Cell Flags:** Uses the lower 16 bits for traversal cost and upper 16 bits for flags—notably `INT_BITS_LOS` (`0b0010_0000`), which flags direct line-of-sight to the goal so actors travel in a straight line without sampling the flow field, alongside `INT_BITS_GOAL` (`0b0100_0000`), pathable (`0b0001_0000`), portal goal (`0b1000_0000`), and impassable (`0b1110_0000`).
- **Operational Failure Modes:** Moving actors pushed by physics collisions into an off-route sector must detect sector drift and request a fresh route; actors tunneling outside world bounds must be clamped or despawned; and `actor_radius` must stay within `world_unit_size * 10`.

## 4. Comparative Architecture Matrix

| Dimension                       | `rerecast` `0.6.0` + `polyanya` `0.18.0`                       | Hierarchical Flow Fields                                | C++ `Recast` + `Detour` + `DetourCrowd`                   |
| ------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------- | --------------------------------------------------------- |
| **Language & License**          | Pure Rust (`MIT/Apache-2.0`), `no_std` core                    | Pure Rust (`MIT/Apache-2.0`)                            | C++ (`Zlib`)                                              |
| **Path Quality**                | Exact any-angle optimal paths across arbitrary polygons        | Grid-quantized + straight-line `INT_BITS_LOS` shortcut  | A* over navmesh polygons + funnel string-pulling          |
| **3D / Multi-Floor Support**    | Full (tiled 3D voxelization + multi-layer bridges/cost layers) | 2D / 2.5D sector grids (3D X-Z projection)              | Full (tiled 3D + off-mesh links)                          |
| **Crowd Scaling (100+ Agents)** | `O(agents)` path queries; needs separate local avoidance       | `O(goals)` field generation; `O(1)` per-agent lookup    | Built-in `DetourCrowd` RVO local steering                 |
| **Wasm & Determinism**          | Native `wasm32` + `libm` deterministic navmesh builds          | Native `wasm32` + integer-heavy deterministic grid math | Requires Emscripten/C++ FFI; platform `libm` variance     |
| **Best Arcade Fit**             | Action-adventure, stealth, arena AI, multi-level platformers   | Bullet-heaven hordes, tower defense, RTS swarms         | Legacy C++ engines or teams needing turnkey `DetourCrowd` |

## 5. Actionable Relevance to ROC Arcade (`#28437`) & `developing-today/code`

1. **Pure-Data Navigation Split for Roc Cartridges:** Keep `rerecast` voxelization/baking in a build-time or host-side Rust tool (with `--features libm` for deterministic CI builds) and serialize compact polygon/layer tables (for `polyanya`) or packed 32-bit sector fields (for flow fields) into cartridge assets so Roc gameplay code stays pure, deterministic, and Wasm-portable.
2. **Match Algorithm to Arcade Genre:** Use **Hierarchical Flow Fields** for high-entity-count horde/tower-defense/RTS cartridges in the ROC Arcade Catalog (where 1–2 player targets drive 500+ enemies), and **`rerecast` + `polyanya`** for 2D/3D arena, stealth, or multi-level cartridges requiring exact any-angle paths and conditional doors/bridges.
3. **Avoid `Mesh3d` NavMesh Drift:** When integrating with physics hosts (Avian `0.6+` or custom collider geometry), always bake navmeshes from collision shapes (`avian_rerecast` pattern) rather than render meshes so AI agents never clip into invisible walls or stall on decorative geometry.

## 6. Related Catalog Entries

- [Avian Physics 0.4 to 0.8 (2025–2026): ECS-Native Bevy 0.20, OBVHs, CCD Rework & Rapier Trade-offs](./avian-physics-04-to-08-2025-2026-ecs-native-bevy-020-obvhs-ccd-rework-and-rapier-tradeoffs-2026.md)
- [Bevy 0.16 to 0.20: ECS Relationships, GPU-Driven Rendering, Solari & Feature Collections](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
- [Factorio 2.0 to 2.1 Deterministic Lockstep Engine: Transport Lines, Fluid Segments & Desync Audits](./factorio-20-to-21-deterministic-lockstep-engine-2025-2026-relative-gap-transport-lines-fluid-segments-heavy-mode-desyncs-and-three-stage-lua-lifecycle-for-roc-arcade-2026.md)
- [Veloren 0.17 to 0.18: Pure-Rust Voxel RPG, ECS, WGPU & Headless Client/Server Architecture](./veloren-017-to-018-jan-2026-pure-rust-voxel-rpg-specs-ecs-wgpu-headless-client-server-wasm-plugin-tar-airshipper-and-gplv3-boundary-for-roc-arcade-2026.md)
- [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64 KB ROMs & Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
- [wgpu & Naga (2025–2026): Pure-Rust WebGPU, Vulkan/Metal/DX12 & WGSL/SPIR-V Translation](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)
