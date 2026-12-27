# Avian Physics 0.4–0.8 (2025–2026): ECS-Native Bevy 0.17–0.20 Physics, OBVHS Broad Phase, CCD Rework, and Rapier Tradeoffs

- **Category**: Games & Engines — Rust / Bevy Physics Engines
- **Last Verified**: 2026-12-27
- **Primary Upstream**: [`avianphysics/avian`](https://github.com/avianphysics/avian) (`avian2d` / `avian3d`, dual-licensed MIT / Apache-2.0)
- **Related Program**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`)
- **Companion Catalog Entries**:
  - [Rapier 0.27–0.30 (2025–2026): Rust Physics, `no_std`, Voxels, `enhanced-determinism`, and `bevy_rapier` Archival](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
  - [Rapier Enhanced Determinism and Postcard Snapshots for ROC Arcade](./rapier-enhanced-determinism-and-postcard-snapshots-for-roc-arcade.md)
  - [Box2D v3 (2024–2026): C11 SIMD, Soft-Step, Multithreaded Determinism, and `box2d-rust`](./box2d-v3-2024-2026-c11-simd-soft-step-multithreaded-determinism-and-box2d-rust-2026.md)
  - [Box3D (C17 Deterministic Physics) and Godot 4.6–4.7 GDExtension Packaging](./box3d-c17-deterministic-physics-and-godot-46-47-gdextension-packaging-2026.md)
  - [Bevy 0.16–0.20: ECS Relationships, GPU-Driven Rendering, Solari, and Feature Collections](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
  - [Bevy 0.19 BSN, Resources-as-Components, GPU Clustering, and `bevy_ggrs` 0.22](./bevy-019-bsn-resources-as-components-gpu-clustering-and-bevy-ggrs-022-2026.md)
  - [Lightyear 0.28–0.31: Bevy 0.20, Replicon, Deterministic Late-Join, Aeronet WebTransport, and JSONL Desync Tracing vs. GGRS](./lightyear-028-to-031-bevy-020-replicon-deterministic-late-join-aeronet-webtransport-and-jsonl-desync-tracing-vs-ggrs-for-roc-arcade-2026.md)

## Executive Summary

With `bevy_rapier` archived and Bevy moving rapidly through `0.17` to `0.20`, [**Avian Physics**](https://github.com/avianphysics/avian) (`avian2d` and `avian3d`, formerly `bevy_xpbd`) has become the primary actively maintained, ECS-native physics engine for Bevy. Between October 2025 (`0.4.0`) and October 2026 (`0.8.0`), maintainer Joona Aalto (`Jondolf`) restructured both the engine internals and the project's governance: moving the crates under the `avianphysics` GitHub organization, decoupling Bevy version-compatibility releases from feature releases, replacing the broad phase with an OBVHS BVH, reworking continuous collision detection (CCD), and shipping graph-colored multithreaded contact solving with simulation islands.

For `developing-today/code`, Avian `0.8` is directly relevant to Bevy `0.20` prototypes, `id-bevy-bridge`, and 2D/3D ROC Arcade titles where ECS ergonomics and Bevy version parity matter more than engine-agnostic `no_std` portability. Where cross-engine determinism, standalone rollback snapshots outside Bevy's ECS `World`, or reduced-coordinate multibody joints are strict requirements, Rapier (`0.27`–`0.30`) or Box2D v3 remain stronger fits.

## Release Timeline (Oct 2025 – Oct 2026)

| Release     | Date       | Bevy Target | Key Verified Changes                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| :---------- | :--------- | :---------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`0.4.0`** | 2025-10-13 | Bevy `0.17` | Cache-friendly solver bodies (prepped for wide SIMD), multithreaded constraint solver via graph coloring, simulation islands for sleeping/waking, force/impulse API overhaul (`ConstantForce`, `ConstantTorque`, `Forces` `QueryData`), full joint reference frames (`JointDamping`, `JointForces`, `EntityConstraint`), voxel colliders, world-space contact points/impulses, benchmarking CLI ([Releases](https://github.com/avianphysics/avian/releases)). |
| **`0.5.0`** | 2026-01-16 | Bevy `0.18` | First release under the decoupled Bevy-update model; zero extra breaking changes beyond Bevy `0.18` migration; repo moved to `avianphysics/avian` org with in-repo Markdown migration guides ([Evolving Avian's Development](https://joonaa.dev/blog/10/evolving-avian-development)).                                                                                                                                                                         |
| **`0.6.0`** | 2026-03-16 | Bevy `0.18` | OBVHS BVH broad phase for large scenes and static geometry; spatial queries reuse the broad-phase BVH; move-and-slide character movement; joint motors ([Releases](https://github.com/avianphysics/avian/releases), [Avian 0.6 thread](https://www.reddit.com/r/rust/comments/1rvn3r4/avian_06_ecsdriven_physics_for_bevy/)).                                                                                                                                 |
| **`0.7.0`** | 2026-06-20 | Bevy `0.19` | Dedicated Bevy `0.19` compatibility update (`v0.6.1...v0.7.0`) ([Releases](https://github.com/avianphysics/avian/releases)).                                                                                                                                                                                                                                                                                                                                  |
| **`0.8.0`** | 2026-10-19 | Bevy `0.20` | Bevy `0.20` support; reworked CCD to reduce ghost collisions at high speeds; large-scene overhead and spawn-time optimizations; debug rendering for `SpatialQuery`; `RUSTSEC-2026-0173` fix migrating away from `proc-macro-error2` ([Releases](https://github.com/avianphysics/avian/releases)).                                                                                                                                                             |

## Core Architecture and Performance Evolution

### ECS-Native Design (No Shadow Physics World)

Unlike wrapper crates that synchronize Bevy `Transform` components into an external physics world and copy results back each tick, Avian stores rigid bodies, velocities, colliders, joints, and spatial query state directly as Bevy ECS components and resources ([`avianphysics/avian` README](https://github.com/avianphysics/avian)). Its plugin stack is modular: teams can swap collision backends (defaulting to Parry via `parry-f32` / `parry-f64`), choose `f32` or `f64` precision, attach custom XPBD constraints via `EntityConstraint`, and enable built-in transform interpolation or extrapolation for fixed-timestep rendering.

### Solver Bodies, Graph Coloring, and OBVHS Broad Phase

Three architectural shifts across `0.4`–`0.8` address Avian's historical performance gap on dense scenes:

1. **Cache-Friendly Solver Bodies and Graph Coloring (`0.4.0`)**: Avian introduced a dedicated solver-body layout designed for cache locality and future wide SIMD vectorization, paired with graph-colored multithreaded contact solving and simulation islands for sleeping/waking resting bodies. In the `0.4.0` release notes, the author reported a **3x speedup** over prior Avian releases with improved multi-core scaling ([Releases](https://github.com/avianphysics/avian/releases), [This Week in Bevy](https://thisweekinbevy.com/issue/2025-10-20-avian-04-easier-profiling-and-logging-improvements)). _(Author-reported figure; not independently benchmarked by this repo.)_
2. **OBVHS Broad Phase and Shared Spatial Queries (`0.6.0`)**: Broad-phase collision detection moved to OBVHS, and `SpatialQuery` (raycasts, shapecasts, point projections, intersection tests) now reuses the same broad-phase BVH instead of maintaining redundant acceleration structures ([Releases](https://github.com/avianphysics/avian/releases)).
3. **CCD Rework and Large-Scene Spawning (`0.8.0`)**: The `0.8.0` release reworked continuous collision detection to avoid ghost collisions on high-speed bodies and reduced per-entity constant overhead. The author reported that scenes with hundreds of thousands of bodies spawn up to an order of magnitude faster ([Releases](https://github.com/avianphysics/avian/releases)). _(Author-reported figure; validate against target arcade entity counts before relying on the multiplier.)_

### Force and Joint API Ergonomics (`0.4`–`0.6`)

Avian `0.4` removed `ExternalForce`, `ExternalTorque`, `ExternalImpulse`, and `ExternalAngularImpulse` in favor of a stricter split:

- **Persistent forces**: `ConstantForce` and `ConstantTorque` components.
- **Transient forces/impulses**: the `Forces` `QueryData` helper, which clears automatically per step (impulses can no longer be persistent).
- **Joints**: Full reference frames (anchor + basis), `JointDamping` and `JointForces` components, per-axis compliance helpers (`with_point_compliance`, `with_swing_compliance`), and `0.6.0` joint motors.

## Known Bottlenecks and Roadmap Limits

In the March 2026 Avian `0.6` technical discussion, the maintainer candidly documented remaining architectural limits that directly affect production game selection ([Avian 0.6 thread](https://www.reddit.com/r/rust/comments/1rvn3r4/avian_06_ecsdriven_physics_for_bevy/)):

- **Single-threaded joint solver**: While contact solving is multithreaded via graph coloring, the joint solver remained single-threaded as of `0.6`.
- **Contact-heavy triangle meshes**: Dense contacts against complex triangle meshes remain a known optimization target.
- **Wide SIMD contact solver**: Solver bodies are laid out for wide SIMD, but full wide-SIMD contact solving remained in progress rather than shipped in `0.6`.
- **No reduced-coordinate (multibody) joints yet**: Large articulated chains rely on XPBD/impulse joints rather than Featherstone-style reduced-coordinate multibodies (which Rapier supports).
- **Single-`World` coupling**: Because physics state lives directly in Bevy's main `World`, running multiple independent `PhysicsWorld` instances in parallel or integrating `big_space` floating-origin worlds requires extra architecture (still under design).
- **ECS ergonomics & networking friction**: `RigidBody` is a single enum component (preventing zero-cost archetype filtering for dynamic-only vs. static-only queries), `LinearVelocity` and `AngularVelocity` are separate components, collider-child collision events do not automatically propagate to parent rigid bodies, and rollback/replicated networking requires careful manual schedule configuration.
- **Determinism flag**: Avian exposes an `enhanced-determinism` Cargo feature flag ([`docs.rs/avian2d`](https://docs.rs/avian2d/latest/avian2d/?search=RevoluteJoint)) backed by Parry's deterministic math path, but full rollback snapshot/restore still depends on Bevy ECS state serialization rather than a self-contained physics-world blob.

## Engine Selection Matrix for `developing-today/code`

| Dimension                            | Avian Physics `0.8`                                            | Rapier `0.27`–`0.30`                                           | Box2D `v3`                                                     |
| :----------------------------------- | :------------------------------------------------------------- | :------------------------------------------------------------- | :------------------------------------------------------------- |
| **License**                          | MIT / Apache-2.0                                               | Apache-2.0                                                     | MIT                                                            |
| **Scope**                            | 2D & 3D (Bevy ECS-native)                                      | 2D & 3D (standalone Rust)                                      | 2D only (C11, SIMD)                                            |
| **Bevy `0.20` Support**              | First-class (`0.8.0`, Oct 2026)                                | `bevy_rapier` archived; manual bridge needed                   | Via C FFI / `box2d-rust` wrapper                               |
| **Standalone Snapshot / Rollback**   | Coupled to Bevy `World` ECS                                    | Self-contained `serde` / `postcard` world blob                 | Self-contained C world state                                   |
| **Multibody (Reduced-Coord) Joints** | Not yet (XPBD/impulse joints)                                  | Yes                                                            | N/A (2D soft-step constraints)                                 |
| **Character Controller Primitive**   | Built-in move-and-slide (`0.6+`)                               | Built-in kinematic controller                                  | Shape casts / custom                                           |
| **Best Fit in This Repo**            | Bevy `0.20` 2D/3D games, `id-bevy-bridge`, rapid ECS iteration | Headless/Wasm/Roc host deterministic simulation, GGRS rollback | High-density 2D arcade physics with strict C11 SIMD throughput |

## Actionable Recommendations for `developing-today/code`

1. **Default to Avian `0.8` for Bevy `0.20` Interactive Prototypes**: Whenever an arcade prototype or `id-bevy-bridge` viewport runs natively on Bevy `0.20` and does not need headless `no_std` execution outside Bevy, prefer `avian2d = "0.8"` / `avian3d = "0.8"` over maintaining a custom Rapier-to-Bevy sync layer.
2. **Keep Rapier for Headless Roc Host & Rollback-First Titles**: For ROC Arcade titles that must run deterministic simulation ticks inside a headless Rust/Roc host or snapshot/restore state every frame for GGRS/Lightyear rollback without serializing an entire Bevy `World`, keep Rapier (`enhanced-determinism` + `postcard` snapshots) as the simulation core and treat Bevy strictly as a presentation client.
3. **Audit `SpatialQuery` Debug Rendering and CCD in Fast 2D Arcade Games**: For pinball, breakout, shmup, or high-velocity projectile games in Bevy `0.20`, benchmark Avian `0.8`'s reworked CCD and enable `SpatialQuery` debug rendering during playtesting to catch tunneling and ghost-collision regressions early.
4. **Pin Supply-Chain Minimum to `0.8.0+`**: Require `avian2d`/`avian3d >= 0.8.0` in any Bevy `0.20` Cargo workspace to inherit the `RUSTSEC-2026-0173` fix (removal of `proc-macro-error2`).

## Primary Sources

- [`avianphysics/avian` GitHub Repository](https://github.com/avianphysics/avian) — Architecture, feature list, `0.8` usage example, MIT/Apache-2.0 licensing.
- [`avianphysics/avian` Releases (`v0.4.0`–`v0.8.0`)](https://github.com/avianphysics/avian/releases) — Release dates, Bevy `0.17`–`0.20` targets, OBVHS BVH broad phase, CCD rework, large-scene optimization, `SpatialQuery` debug rendering, `RUSTSEC-2026-0173` fix.
- [Evolving Avian's Development — Joona Aalto (2026-01-16)](https://joonaa.dev/blog/10/evolving-avian-development) — Decoupled Bevy-update release cadence, `avianphysics` org governance, in-repo Markdown migration guides.
- [This Week in Bevy — Avian 0.4 Release Summary (2025-10-20)](https://thisweekinbevy.com/issue/2025-10-20-avian-04-easier-profiling-and-logging-improvements) — Avian `0.4` solver bodies, graph coloring, simulation islands, voxel colliders, and benchmarking CLI.
- [Avian 0.6 Technical Discussion (`r/rust`, 2026-03-17)](https://www.reddit.com/r/rust/comments/1rvn3r4/avian_06_ecsdriven_physics_for_bevy/) — Maintainer breakdown of move-and-slide, joint motors, OBVHS, single-threaded joint solver limit, wide-SIMD/multibody roadmap, and ECS networking tradeoffs.
- [`docs.rs/avian2d` API Documentation](https://docs.rs/avian2d/latest/avian2d/?search=RevoluteJoint) — `enhanced-determinism` Cargo feature flag and crate API reference.
