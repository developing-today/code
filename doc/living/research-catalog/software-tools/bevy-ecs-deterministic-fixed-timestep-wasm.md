# Bevy ECS: Deterministic Fixed-Timestep Simulation, WebGPU & Wasm32 Portability

- **Slug**: `bevy-ecs-deterministic-fixed-timestep-wasm`
- **Status**: `r2` (promoted from `r1` starter draft)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b014-v1`)
- **Last Verified**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

**Bevy** paired with **`bevy_ggrs`** (`0.21` for Bevy `0.18` / `ggrs 0.12.0`; `0.22` for Bevy `0.19` / `ggrs 0.13.0`) and **Rapier** (`enhanced-determinism`) demonstrates that a full-featured Rust ECS can run deterministic rollback multiplayer on native and `wasm32-unknown-unknown` targets ([`bevy_ggrs` Architecture](https://github.com/gschup/bevy_ggrs/blob/main/docs/architecture.md), [`bevy_ggrs` on crates.io](https://crates.io/crates/bevy_ggrs), [Rapier Bevy Determinism Guide](https://rapier.rs/docs/user_guides/bevy_plugin/determinism)). However, achieving cross-platform bit-exact determinism requires strict discipline around entity ID reconciliation (`RollbackId` + `RollbackOrdered`), explicit component snapshot registration, `libm` math features, and disabling incompatible SIMD widths—while even a stripped 2D Bevy Wasm32 build still lands around **9 MB uncompressed / 2.6 MB Brotli** on the wire ([Building a Game with Bevy for the Web](http://www.webassembly-wasm.com/production-wasm-workloads-and-deployment/graphics-games-and-simulation/building-a-game-with-bevy-for-the-web/)). For ROC Arcade (`#28437`), Bevy is a valuable reference for ECS rollback mechanics, but far too heavy per cartridge compared to lean pure-Roc / WASM-4-style flat-state cartridges.

## 2. Architecture & Rollback Loop Mechanics

### 2.1 `bevy_ggrs` Schedule Mapping & Entity Identity

In `bevy_ggrs`, a single system (`run_ggrs_schedules`, running in `PreUpdate` by default) accumulates real-world delta time into a fixed-timestep accumulator, polls the active GGRS `Session` for remote inputs, and drives three dedicated Bevy schedules per `GgrsRequest` ([`bevy_ggrs` Architecture](https://github.com/gschup/bevy_ggrs/blob/main/docs/architecture.md)):

| GGRS Request    | `bevy_ggrs` Schedule | Responsibility                                                                                                        |
| :-------------- | :------------------- | :-------------------------------------------------------------------------------------------------------------------- |
| `SaveGameState` | `SaveWorld`          | Snapshots registered components/resources; computes per-entity `ChecksumPart` hashes and XORs into `Checksum`         |
| `LoadGameState` | `LoadWorld`          | Rewinds world state, reconciles spawned/despawned entities via `RollbackEntityMap`, and remaps stale `Entity` handles |
| `AdvanceFrame`  | `AdvanceWorld`       | Swaps `Time<()>` to `Time<GgrsTime>`, runs user systems in `GgrsSchedule`, then restores `Time<Virtual>`              |

Because Bevy `Entity` IDs are **not stable across despawn/respawn cycles**, `bevy_ggrs` introduces three core primitives ([`bevy_ggrs` Architecture](https://github.com/gschup/bevy_ggrs/blob/main/docs/architecture.md), [`bevy_ggrs` on crates.io](https://crates.io/crates/bevy_ggrs)):

- **`Rollback`** (often attached via `#[require(Rollback)]`): marker component whose `on_add` hook assigns a stable `RollbackId`.
- **`RollbackId` & `RollbackOrdered`**: immutable logical key and insertion-ordered registry used both as snapshot map keys and for deterministic checksum iteration order.
- **Pluggable Snapshot Strategies**: `ComponentSnapshotPlugin<S>` / `ResourceSnapshotPlugin<S>` support fast `Copy`/`Clone` strategies (`rollback_component_with_copy`, `rollback_component_with_clone`) down to slower `Reflect + FromWorld` dynamic reflection.

### 2.2 Cross-Platform Determinism & Physics (`Rapier` / `glam`)

Even with a fixed timestep (`RapierPhysicsPlugin::in_fixed_schedule()`), Rapier's Bevy determinism guide enumerates four mandatory constraints for cross-architecture (x86_64, ARM64 Android, `wasm32`) agreement ([Rapier Bevy Determinism Guide](https://rapier.rs/docs/user_guides/bevy_plugin/determinism)):

1. **Enable `enhanced-determinism` and disable `simd8`**: `simd8` changes SIMD lane width and creates its own determinism domain; conversely, `parallel` (Rayon) _can_ be combined with `enhanced-determinism` without thread-count drift.
2. **IEEE 754-2008 Compliance**: Rely on strict IEEE 754-2008 hardware/Wasm arithmetic for `+`, `-`, `*`, `/`.
3. **Deterministic Transcendentals (`libm` / `nalgebra`)**: Standard `f32::sin`/`cos` and Bevy's default `Quat::from_rotation_y` are _not_ cross-platform deterministic unless Bevy's `libm` feature is enabled and physics setup calls `nalgebra::ComplexField` / `RealField` traits instead of `std`.
4. **Canonical Spawn & Modification Order**: Entities with physics components must be spawned, mutated, and despawned in identical order across peers so internal sets match.

## 3. Benchmarks, Wasm32 Bundle Size & WebGPU/WebGL2 Trade-Offs

| Build Stage (Small 2D Bevy Game)                          | Wasm32 Size                                            | Transfer / Runtime Notes                                                                                   |
| :-------------------------------------------------------- | :----------------------------------------------------- | :--------------------------------------------------------------------------------------------------------- |
| **Default Bevy features**                                 | ~31 MB uncompressed                                    | Unsuitable for instant-load browser/mobile arcade sessions                                                 |
| **Unused features disabled** (`default-features = false`) | ~14 MB uncompressed                                    | Largest single lever; keep only `bevy_render`, `bevy_core_pipeline`, `bevy_sprite`, `bevy_winit`, `webgl2` |
| **`opt-level = "z"` + LTO + `wasm-opt -Oz`**              | ~9 MB uncompressed                                     | Typical stripped Bevy 2D floor (5–15 MB range)                                                             |
| **Brotli on the wire**                                    | **~2.6 MB** (vs. ~3.7 MB gzipped in community reports) | Still ~50–200× larger than a pure-Roc / WASM-4 cartridge                                                   |

_Sources_: [Building a Game with Bevy for the Web](http://www.webassembly-wasm.com/production-wasm-workloads-and-deployment/graphics-games-and-simulation/building-a-game-with-bevy-for-the-web/), [r/bevy Wasm binary size report](https://www.reddit.com/r/bevy/comments/1bok7pr/wasm_binary_sizes/).

### WebGPU vs. WebGL2 & Mobile Browser Constraints

- **Single-Threaded ECS in Wasm**: Bevy's ECS runs single-threaded in standard Wasm32 builds (browser threads require `SharedArrayBuffer`, atomics, and Cross-Origin Isolation headers).
- **WebGPU vs. WebGL2**: WebGPU unlocks Bevy's full renderer and compute shaders on modern Chromium/desktop browsers, whereas **WebGL2** remains mandatory as a fallback for universal mobile Safari/Firefox reach (trading away compute shaders and some texture formats).
- **Browser Lifecycle Traps**: Games must pause their fixed-step accumulator on `visibilitychange` to prevent massive catch-up simulation jumps on backgrounded tabs, and gate Web Audio behind a click-to-play user gesture.

## 4. Failure Modes & Comparison Against Flat-State Cartridges

1. **Silent Desyncs from Unregistered State**: Forgetting to register a single resource, timer, or ECS component with `bevy_ggrs` leaves stale state across rollbacks, causing subtle divergence only caught by `Session::SyncTest` and per-frame checksums.
2. **Entity-Handle Remapping Complexity**: Any component storing an `Entity` reference requires `RollbackEntityMap` fixup during `LoadWorldSystems::Mapping`—overhead that completely disappears when a game uses a single flat, `Copy`-able or immutable value-type state struct.
3. **Mobile Cold-Start Penalty**: Downloading, compiling, and instantiating a 9 MB Wasm binary (2.6 MB Brotli) plus `wgpu` shader compilation creates multi-second cold starts on mid-range Android devices—unacceptable when switching rapidly across a 298-game arcade catalog.
4. **Unmaintained Matchbox Demo**: The upstream `bevy_ggrs` Matchbox browser P2P demo is explicitly marked unmaintained ([`bevy_ggrs` on crates.io](https://crates.io/crates/bevy_ggrs)), meaning WebRTC signaling/transport maintenance falls on the host application.

## 5. Epistemic Classification

- **Verified Facts**: `bevy_ggrs` schedule architecture (`SaveWorld`/`LoadWorld`/`AdvanceWorld`), `Rollback`/`RollbackId`/`RollbackOrdered`/`RollbackEntityMap`, `SaveWorldSystems::Checksum` XOR hashing, `Time<GgrsTime>` swap, Bevy `0.18`/`0.19` compatibility matrix, and unmaintained Matchbox demo status ([`bevy_ggrs` Architecture](https://github.com/gschup/bevy_ggrs/blob/main/docs/architecture.md), [crates.io](https://crates.io/crates/bevy_ggrs)); Rapier `enhanced-determinism` vs. `simd8` incompatibility, `parallel` compatibility, `nalgebra::ComplexField` requirement, and Bevy `libm` requirement ([Rapier Determinism Guide](https://rapier.rs/docs/user_guides/bevy_plugin/determinism)).
- **Reported Measurements**: The 31 MB → 14 MB → 9 MB (`wasm-opt -Oz`) → 2.6 MB Brotli progression and ~3.7 MB gzipped community report reflect third-party benchmark guides and developer reports rather than an automated upstream Bevy CI benchmark ([Building a Game with Bevy for the Web](http://www.webassembly-wasm.com/production-wasm-workloads-and-deployment/graphics-games-and-simulation/building-a-game-with-bevy-for-the-web/), [r/bevy](https://www.reddit.com/r/bevy/comments/1bok7pr/wasm_binary_sizes/)).
- **Speculation / Forward Design**: Adopting `bevy_ggrs`'s `SyncTest` checksum-verification pattern inside ROC Arcade's pure-Roc fixed-step host harness—without adopting Bevy's multi-megabyte ECS/renderer runtime per cartridge—should give us rollback-grade determinism at a fraction of the Wasm payload size.

## 6. Concrete Relevance to `id`, Roc, Launchpad, Super, and Fleet

- **ROC Arcade (`#28437`) & Roc**: Do **not** embed Bevy per arcade cartridge. Keep cartridges as pure, immutable Roc state machines (`step : State, Input -> State`) compiled to compact Wasm/native modules, and steal two proven `bevy_ggrs` verification patterns: (1) a `SyncTest` mode that forces N-frame rollbacks every tick in CI to catch state leaks, and (2) deterministic per-tick state checksums.
- **`id` & `Launchpad`**: Enforce `visibilitychange` accumulator pausing, click-to-play Web Audio unlock, and WebGL2 fallback detection in `Launchpad`'s browser arcade shell; pair `id`'s Iroh/WebRTC transport with GGRS-style input-delay/rollback framing rather than depending on unmaintained Matchbox demos.
- **`Super` & `Fleet`**: Reserve Bevy for standalone flagship 3D/rich-ECS apps where a 2.6–4 MB compressed Wasm payload is justified, and enforce `libm` + `enhanced-determinism` + `visibilitychange` checks in `Fleet` CI for any Bevy targets.

## 7. Related Catalog Entries

- [GGPO & GGRS Rollback Netcode](../protocols-standards/ggpo-ggrs-rollback-netcode-deterministic-arcade.md)
- [WASM-4 & TIC-80 Fantasy Console Architectures](./wasm4-tic80-fantasy-console-architectures.md)
- [UX Mobile & Accessibility](../crosscutting/ux-mobile-accessibility.md)

## 8. Primary Citations

- [`gschup/bevy_ggrs` — Architecture Documentation (`SaveWorld`/`LoadWorld`/`AdvanceWorld`, `RollbackId`, Checksums)](https://github.com/gschup/bevy_ggrs/blob/main/docs/architecture.md)
- [`bevy_ggrs` — crates.io Package & Compatibility Matrix](https://crates.io/crates/bevy_ggrs)
- [`gschup/ggrs` — GGRS P2P Rollback Networking Library (GitHub)](https://github.com/gschup/ggrs)
- [Rapier.rs — Bevy Plugin Determinism Guide (`enhanced-determinism`, `libm`, `ComplexField`)](https://rapier.rs/docs/user_guides/bevy_plugin/determinism)
- [Building a Game with Bevy for the Web — Wasm32 Size, WebGPU/WebGL2 & Mobile Guide](http://www.webassembly-wasm.com/production-wasm-workloads-and-deployment/graphics-games-and-simulation/building-a-game-with-bevy-for-the-web/)
