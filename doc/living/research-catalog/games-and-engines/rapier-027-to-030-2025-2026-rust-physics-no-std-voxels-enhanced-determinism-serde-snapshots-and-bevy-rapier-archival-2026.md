# Rapier (`0.27`–`0.30.1+`, 2025–2026): Pure-Rust 2D/3D Physics, `no_std`, Dynamic Voxels, `enhanced-determinism`, and `bevy_rapier` Archival

- **Status**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [rapier-enhanced-determinism-and-postcard-snapshots-for-roc-arcade.md](./rapier-enhanced-determinism-and-postcard-snapshots-for-roc-arcade.md)
  - [ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)
  - [roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)

## 1. Architecture & 2025–2026 Evolution

**Rapier** (`rapier2d` / `rapier3d`, built by Dimforge) is the flagship pure-Rust 2D and 3D rigid-body physics engine, pairing the `parry` geometric collision crate with an impulse/non-linear constraint solver, continuous collision detection (CCD), multibody joints, and first-class WebAssembly (`rapier.js`) bindings ([dimforge/rapier CHANGELOG](https://github.com/dimforge/rapier/blob/master/CHANGELOG.md); [dimforge/rapier.js CHANGELOG](https://github.com/dimforge/rapier.js/blob/master/CHANGELOG.md)).

Key 2025–2026 milestones (`v0.27` through `v0.30.1` and `2026` master):

- **`no_std` & Partial `no_alloc` Support (`#928`)**: Rapier introduced `std`/`alloc` feature gating so core physics compiles in `no_std` environments and a subset builds without `alloc` (including `spirv` GPU targets), alongside `bytemuck::NoUninit` and `#[repr(u32)]` on `InteractionGroups` / `Group` / `InteractionTestMode` for zero-copy GPU upload ([dimforge/rapier CHANGELOG](https://github.com/dimforge/rapier/blob/master/CHANGELOG.md)).
- **`PhysicsWorld` Ergonomic Wrapper**: Bundles `RigidBodySet`, `ColliderSet`, broad/narrow phases, islands, joints, CCD solver, gravity, and integration parameters into a single struct with `wake_up` / `active_bodies` / joint-iteration helpers, eliminating boilerplate for standalone hosts ([dimforge/rapier CHANGELOG](https://github.com/dimforge/rapier/blob/master/CHANGELOG.md)).
- **Reworked Broad-Phase & Dynamic Voxel Colliders**: `0.27+` overhauled the broad-phase to serve scene queries directly without per-frame acceleration-structure rebuilds, and added dynamic **Voxels** colliders supporting CCD, shape-casting, and voxel-vs-voxel/compound collision forces ([dimforge/rapier.js CHANGELOG](https://github.com/dimforge/rapier.js/blob/master/CHANGELOG.md)).
- **Non-Linear Constraint Solver & Velocity Controllers**: Improved joint convergence via a non-linear constraints solver (`#579`) and added `PdController` / `PidController` + `RigidBodyPosition::pose_errors` for physics-driven character controllers (`v0.30.1`, Oct 17, 2025), plus pure-Rust `mjcf-rs` / `rapier3d-mjcf` (MuJoCo) and `rapier-py-*` Python wheels ([dimforge/rapier CHANGELOG](https://github.com/dimforge/rapier/blob/master/CHANGELOG.md)).
- **`dimforge/bevy_rapier` Archived (Sep 24, 2026)**: Dimforge officially archived `bevy_rapier` on September 24, 2026 (its final PRs targeted Bevy `0.17` / Rapier `0.29`), leaving standalone `rapier` or Bevy-native `avian` as the forward path for Bevy `0.18+` projects ([dimforge/bevy_rapier](https://github.com/dimforge/bevy_rapier/pulls)).

## 2. Determinism, Snapshots & Rollback Netcode Trade-Offs

- **Cross-Platform Determinism (`enhanced-determinism`) vs. SIMD**: Rapier maintainer Sébastien Crozet confirmed in January 2026 that `enhanced-determinism` (strict cross-platform IEEE-754 bit-reproducibility across x86_64, ARM64, and Wasm32) still **cannot be combined with `simd`** builds, though most 2025–2026 broad-phase and voxel speedups benefit non-SIMD builds as well ([Rapier 2025 Review / 2026 Goals Discussion](https://www.reddit.com/r/rust/comments/1q8ifbp/the_rapier_physics_engine_2025_review_2026_goals/)).
- **Format-Agnostic `serde` Rollback Snapshots**: Because Rapier and Parry implement `serde::Serialize` / `Deserialize` cleanly without locking users to `bincode`, games can serialize full `PhysicsWorld` snapshots with compact formats like `postcard` (reported ~10% faster than `bincode v1` in community world-snapshot tests) for `GGRS` rollback frames ([Rapier 2025 Review Discussion](https://www.reddit.com/r/rust/comments/1q8ifbp/the_rapier_physics_engine_2025_review_2026_goals/)). Note also a `v0.30` fix for `BroadphaseMultiSap` `serde_json` serialization.

## 3. Cross-Platform, Wasm & Android Implications

- **Wasm (`rapier.js` & Rust `wasm32`)**: Rapier compiles cleanly to `wasm32-unknown-unknown` with zero C/C++ FFI, making it simpler to package than C++ `Jolt` or `Box2D` on Web and Android 16 KB page-aligned `.so` builds.
- **Failure Modes**:
  1. Enabling `simd` accidentally breaks cross-architecture rollback determinism between x86_64 desktops, Android ARM64, and Browser Wasm.
  2. Kinematic rigid bodies previously fell asleep at very low non-zero velocities before `v0.30.1` fixed slow moving platforms.
  3. Snapshot size scales with active rigid-body/island count—large 2D arcade scenes still require separating ephemeral VFX particles out of the deterministic physics world.

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: `v0.30.1` (Oct 17, 2025) and 2026 changelog additions (`no_std`/`no_alloc`, `PhysicsWorld`, `PdController`/`PidController`, `mjcf-rs`, `rapier-py-*`, `bytemuck::NoUninit`), `rapier.js` reworked broad-phase & dynamic Voxels colliders, `enhanced-determinism` incompatibility with `simd`, and `dimforge/bevy_rapier` archival on Sep 24, 2026.
- **Community Claims**: `postcard` being ~10% faster than `bincode v1` for game-world snapshot serialization is a single-developer benchmark report; actual speed depends on collider count and entity layout.
- **Speculation / Open Questions**: Whether Dimforge's 2026 GPU physics / `spirv` experiments will eventually offer a deterministic GPU solver or remain strictly non-deterministic for high-body-count simulations.

## 5. Relevance to `ROC Arcade` (`#28437`)

- **Default 2D Deterministic Physics Candidate**: `rapier2d` with `enhanced-determinism` + `serde` (`postcard`) + `PhysicsWorld` gives `ROC Arcade` a pure-Rust, zero-C-FFI physics core that compiles identically across Linux, macOS, Android, and `wasm32`—and integrates directly with `GGRS` BLAKE3 checksum desync harnesses without depending on the archived `bevy_rapier` crate.
- **Next Step**: Benchmark `rapier2d` (`enhanced-determinism`) `postcard` snapshot size and step time against custom fixed-point physics in [rapier-enhanced-determinism-and-postcard-snapshots-for-roc-arcade.md](./rapier-enhanced-determinism-and-postcard-snapshots-for-roc-arcade.md).
