# Box2D v3 & `box2d-rust` vs Rapier 0.30–0.35 for ROC Arcade 2D Physics

- **Slug**: `box2d-v3-and-box2d-rust-vs-rapier-030-for-roc-arcade-2d-physics-starter`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (promoted from `r1` starter draft — primary-source grounded architecture, determinism, rollback, and ROC Arcade evaluation)
- **Created**: `2026-12-23`
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-01`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related Articles**:
  - [Box2D v3.0–v3.1+ & `box2d-rust` C11 SIMD & Determinism](./box2d-v3-2024-2026-c11-simd-soft-step-multithreaded-determinism-and-box2d-rust-2026.md)
  - [Rapier 0.27–0.30 Rust Physics & Enhanced Determinism](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
  - [Rapier Enhanced Determinism & Postcard Snapshots for ROC Arcade](./rapier-enhanced-determinism-and-postcard-snapshots-for-roc-arcade.md)
  - [GGPO Rollback Netcode Determinism & Snapshot Costs](./ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md)

## Executive Summary

For the 298-game **ROC Arcade Catalog**, choosing a 2D rigid-body physics core is a cross-platform determinism, snapshot serialization, and Wasm binary-budget problem rather than a raw peak-body-count contest. **Box2D v3** (`v3.0` Aug 2024, `v3.1.0` Apr 2025, `v3.1.1` Jun 2025, plus 2026 solver updates) is a ground-up C11 data-oriented rewrite featuring a handle-based API, Erin Catto's **Soft Step (`TGS_Soft`)** sub-stepping solver, graph-colored 4-wide SIMD (custom SSE2/NEON intrinsics replacing `SIMDE` in v3.1), and hybrid speculative + TOI continuous collision detection (CCD) without polygon skins. **Rapier** (`0.27`–`0.30.1` through **`0.35.0`** in Aug 2026) is a pure-Rust engine (`rapier2d` + `parry2d`) that closed the determinism-vs-performance gap in 2026: after adding `no_std`/partial `no_alloc`, `bytemuck::NoUninit` on `InteractionGroups`, reworked broad-phase, and dynamic voxel colliders in `0.27`–`0.30`, **Rapier `0.35`** ships **parallel SIMD solving and cross-platform determinism enabled in the same build by default**, alongside mature `serde`/`postcard` full-world snapshots.

**Recommended ROC Arcade Posture**: Standardize on **`rapier2d` (`enhanced-determinism` + `serde-serialize` with `postcard`)** as the primary Rust host physics module for multiplayer/rollback and `wasm32-unknown-unknown` ROC Arcade titles, because pure-Rust compilation eliminates C11 FFI/libc shims on Wasm/Android and provides battle-tested full-world serialization for 8-frame GGPO rollback. Reserve **Box2D v3** (or a pure-Rust port such as `box2d-rust` once snapshot parity matures) for single-player or local-host heavy-stacking/chain-collider scenes where Box2D's `TGS_Soft` sub-stepping and ghost-vertex-free chain shapes are decisive.

## Architecture & Evolution (2024–2026)

### Box2D v3.0 → v3.1+ (C11 Rewrite)

- **Flat Handle-Based C11 API**: Released August 11, 2024 (`v3.0`), Box2D v3 replaced v2's object-oriented C++ pointer graph with opaque integer IDs (`b2WorldId`, `b2BodyId`, `b2ShapeId`, `b2JointId`) backed by contiguous pools, eliminating pointer-chasing and dangling-pointer UB across FFI boundaries.
- **Soft Step (`TGS_Soft`) Solver**: Combines Temporal Gauss-Seidel sub-stepping with analytic soft-constraint spring/damper parameters, enabling stable high-mass-ratio stacks and long joint chains without excessive iteration counts.
- **Graph Coloring & Custom 4-Wide SIMD**: Islands and constraints are partitioned via graph coloring so independent constraints solve concurrently across worker threads and 4-wide SIMD lanes. In `v3.1.0` (Apr 2025), Box2D replaced `SIMDE` with direct SSE2 (default on x86_64 over AVX2 for wider portability and predictable throughput) and ARM NEON intrinsics; 2026 updates further optimized coloring by treating kinematic bodies like static bodies during constraint coloring.
- **Hybrid Speculative + TOI CCD**: Replaced v2's polygon skin padding with speculative contacts paired with continuous swept TOI casts for fast bullets/pinballs, preventing tunneling while keeping static geometry flush.

### Rapier `0.27`–`0.30` → `0.35` (Pure-Rust Evolution)

- **Embedded & Wasm Readiness (`0.27`–`0.30`)**: Rapier introduced `no_std` and partial `no_alloc` support (`#928`), `#[repr(u32)]` + `bytemuck::NoUninit` on `InteractionGroups` for zero-copy FFI/GPU buffer packing, an ergonomic `PhysicsWorld` wrapper, a reworked broad-phase, and dynamic voxel colliders.
- **Unified Parallel SIMD + Cross-Platform Determinism (`0.35`, Aug 2026)**: Historically, Rapier forced a build-time trade-off between `simd-stable` / `parallel` throughput and `enhanced-determinism` (which relied on `libm` transcendental/trig consistency and deterministic iteration order). As documented in the `godot-rapier` `v0.35.0` release notes (Aug 8, 2026), Rapier `0.35` ships **parallel SIMD solving and cross-platform determinism enabled together in the same build by default**, alongside rope and fixed joints, per-body solver iterations, per-joint stiffness/toggling, and joint warm starting.
- **Ecosystem Shift**: `bevy_rapier` moved toward archival as the Bevy ecosystem consolidated around `avian`, making standalone `rapier2d` (without Bevy glue) the cleanest long-term integration path for custom Rust hosts like the ROC Arcade runtime.

## Comparative Matrix: Box2D v3 (`box2d-rust`) vs Rapier `0.30`–`0.35`

| Dimension                  | Box2D v3 (C11 / `box2d-rust`)                                                                                                          | Rapier 2D (`0.30`–`0.35`, Rust)                                                                                                         | ROC Arcade Implication                                                                                                 |
| :------------------------- | :------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------- |
| Implementation Language    | C11 core (FFI/bindgen) or third-party Rust port (`box2d-rust`)                                                                         | Native pure Rust (`rapier2d` + `parry2d`)                                                                                               | Pure Rust avoids C toolchain / `emscripten` / NDK sysroot friction on `wasm32` and Android ARM64                       |
| Solver Architecture        | `TGS_Soft` sub-stepping + graph-colored 4-wide SSE2/NEON SIMD                                                                          | Projected Gauss-Seidel / TGS + warm-started joints; `0.35` unifies parallel SIMD + determinism                                          | Both handle 60 Hz arcade stacks; Box2D excels on deep vertical stacks, Rapier `0.35` closes multi-core determinism gap |
| Cross-Platform Determinism | Deterministic across same-ISA/compiler builds; C11 FMA/transcendental drift requires strict `-ffp-contract=off` and deterministic math | `enhanced-determinism` uses `libm` + deterministic BTree/slot ordering; unified with SIMD/parallel in `0.35`                            | Rapier is lower-risk for x86_64 ↔ ARM64 ↔ `wasm32` lockstep/GGPO netplay                                               |
| Rollback Snapshots (GGPO)  | No official stable full-world binary snapshot format in C11 core (experimental/custom serialization required)                          | First-class `serde` on all world sets (`RigidBodySet`, `ColliderSet`, `ImpulseJointSet`, `IslandManager`) + compact `postcard` encoding | Rapier directly fits 8-frame GGPO rollback budgets without maintaining a custom serializer                             |
| CCD & Chain Geometry       | Speculative contacts + TOI sweeps; dedicated `b2ChainId` with ghost-vertex mitigation                                                  | Swept TOI CCD (`ccd_enabled`) + polyline/trimesh colliders                                                                              | Box2D chain shapes prevent seam-snagging in pinball/platformers; Rapier requires careful edge-normal tuning            |
| Licensing & Maintenance    | MIT (Erin Catto upstream; third-party Rust ports track upstream with lag)                                                              | Apache-2.0 (Dimforge, actively maintained in Rust)                                                                                      | Both permissive; Rapier avoids upstream-to-port drift                                                                  |

## Failure Modes, Trade-Offs & Performance Nuances

1. **Wrapper Benchmarks vs Core Engine Behavior**: Community Godot physics comparisons (e.g., `r/godot` threads comparing `godot-rapier` `v0.35`, `godot-box2d-v3`, and `Jolt`) report instability or threading crashes in third-party `godot-box2d-v3` bindings and note that multi-threaded Rapier can consume higher aggregate CPU across cores than single-threaded Box2D while remaining stable on joint grids and pyramids. These wrapper artifacts must not be conflated with official C11 Box2D core stability.
2. **Floating-Point & FMA Divergence on `wasm32` vs ARM64**: Even with deterministic iteration order, hardware fused multiply-add (FMA) on ARM64 vs non-FMA `wasm32` or x86_64 SSE2 silently diverges within seconds of pinball/brick-breaker play unless FMA contraction is disabled and transcendental functions (`sin`, `cos`, `atan2`, `sqrt`) route through a single software implementation (`libm` in Rapier's `enhanced-determinism`).
3. **Rollback Snapshot Bandwidth**: In an 8-frame GGPO rollback loop at 60 Hz, a physics engine must snapshot every frame and potentially re-simulate up to 8 frames inside a single 16.67 ms budget (~2 ms/frame ceiling including rendering). Rapier's `serde` + `postcard` serialization captures full world state cleanly, whereas Box2D v3 requires manual extraction of internal contact caches and island sleep flags to avoid warm-start desyncs after rollback.
4. **Seam Snagging on Tilemaps**: Platformers and pinball tables built from adjacent box colliders suffer internal-edge snagging. Box2D v3 solves this natively via one-sided `b2ChainId` ghost-vertex segments; in Rapier, ROC Arcade titles should merge contiguous static tiles into polylines/convex hulls or use capsule/rounded-convex player colliders.

## Verified Facts vs Vendor Claims vs Speculation

- **Verified Facts**:
  - Box2D `v3.0` shipped Aug 11, 2024 as a C11 rewrite with handle-based IDs, Soft Step solver, graph-colored multithreading, and 4-wide SIMD; `v3.1.0` (Apr 2025) replaced `SIMDE` with custom SSE2/NEON intrinsics and defaulted x86_64 builds to SSE2 over AVX2.
  - Rapier `0.27`–`0.30` added `no_std`/partial `no_alloc` (`#928`), `bytemuck::NoUninit` on `InteractionGroups`, reworked broad-phase, and dynamic voxel colliders.
  - `godot-rapier` `v0.35.0` (Aug 8, 2026) documents Rapier `0.35` shipping parallel SIMD + cross-platform determinism enabled in the same build by default, plus rope/fixed joints, per-body solver iterations, per-joint stiffness/toggling, and joint warm starting.
- **Vendor Claims**:
  - Upstream Box2D v3 release notes highlight substantial multi-core scaling and improved high-mass-ratio stack stability from `TGS_Soft` sub-stepping.
  - Dimforge / `godot-rapier` release posts position Rapier `0.35`'s unified parallel-SIMD + determinism build as eliminating the prior need to maintain separate deterministic and SIMD binaries.
- **Speculation & Open Benchmarks (Deferred to Local CI Harness)**:
  - Exact `.wasm` binary size delta (stripped + `wasm-opt -Oz` + brotli) between `box2d-rust` and `rapier2d` inside the minimal ROC Arcade host shell has not yet been measured in this repo.
  - Bit-exact SHA-256 state-hash parity across Linux x86_64, Android ARM64, and `wasm32-unknown-unknown` for a 60 Hz 10,000-tick pinball/brick-breaker scene remains to be executed in CI.

## Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **Roc & ROC Arcade Program (`doc/roc-arcade-program/`)**: Pure-Rust `rapier2d` (`enhanced-determinism` + `postcard`) lets the Roc host expose a clean, deterministic, snapshot-capable 2D physics capability over Roc's platform ABI without bundling a C11 compiler into every Wasm/Android build target.
- **`id` & Peer-to-Peer Netplay**: Deterministic `postcard` snapshots pair directly with `id`'s Iroh/QUIC transport for low-latency rollback multiplayer and replay verification across desktop, mobile, and browser peers.
- **Launchpad, Super & Fleet**: Keeping physics pure-Rust simplifies Nix/Cargo cross-compilation in `Launchpad` and `Fleet` CI runners (no custom C11 SIMD flag matrices per target triple) and allows deterministic headless replay tests to run on `Super` without GPU/windowing dependencies.

## Primary Citations

- [Box2D Official Blog — Releasing Box2D 3.0 (Aug 11, 2024)](https://box2d.org/posts/2024/08/releasing-box2d-3.0/)
- [Box2D Documentation — v3.1.0 Release Notes (Apr 2025)](https://box2d.org/documentation/md_release__notes__v310.html)
- [Box2D GitHub Releases (`erincatto/box2d`)](https://github.com/erincatto/box2d/releases)
- [Rapier Official Changelog (`dimforge/rapier`)](https://github.com/dimforge/rapier/blob/master/CHANGELOG.md)
- [Godot Rapier Blog — v0.35.0 Release Notes (Aug 8, 2026)](https://godot.rapier.rs/blog/v0-35-0/)
- [Reddit `r/godot` — Rapier v0.35 vs Godot vs Box2D v3 vs Jolt Benchmarks & Threading Discussion](https://www.reddit.com/r/godot/comments/1vjig1h/rapier_vs_godot_vs_box2d3d_vs_jolt/)
