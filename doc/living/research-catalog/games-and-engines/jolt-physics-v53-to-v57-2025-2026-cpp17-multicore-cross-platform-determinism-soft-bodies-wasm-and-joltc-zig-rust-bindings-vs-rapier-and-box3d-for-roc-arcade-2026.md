# Jolt Physics (v5.3–v5.7, 2025–2026): Multicore C++17 Rigid/Soft-Body Architecture, Always-On Determinism, GPU Compute, and Wasm/JoltC/Zig/Rust Bindings vs. Rapier and Box3D

- **Lane**: Research Library Lane 1 — Games & Engines (`games-and-engines`)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Primary Issue / Epic**: `Refs #20785`, ROC Arcade Catalog (`#28437`)
- **Relevance**: ROC Arcade 2.5D/3D cartridge physics, rollback netplay determinism, Godot 4.x host integration, Zig/Rust/Wasm FFI boundaries

## 1. Executive Summary & Release Evolution (2025–2026)

**Jolt Physics** (`jrouwe/JoltPhysics`, MIT-licensed C++17, originally built for _Horizon Forbidden West_ and integrated into Godot 4.4–4.8 as its default-grade 3D physics backend) shipped five major releases between March 2025 and November 2026 (`v5.3.0` through `v5.7.0`), culminating in **always-on deterministic simulation**, a **15% faster / 40% lower-memory average-contact-point friction solver**, **GPU compute shaders (DX12/Vulkan/Metal)**, **WASM64 + RISC-V RVV SIMD**, and **glTF `KHR_physics_rigid_bodies`** motor parity ([JoltPhysics Releases](https://github.com/jrouwe/JoltPhysics/releases)):

| Release      | Date         | Verified Key Changes                                                                                                                                                                                                                                                                                                                                                                                   |
| :----------- | :----------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v5.3.0`** | `2025-03-15` | `MeshShape` up to 110M triangles (25% faster build, 1000x fewer allocations); **WASM64**, RISC-V, LoongArch, PowerPC LE; custom `UnorderedMap`/`UnorderedSet` replacing STL; fixed macOS `std::push_heap` determinism bug; `CharacterID` for deterministic `CharacterVirtual` collisions.                                                                                                              |
| **`v5.4.0`** | `2025-09-27` | Cosserat rods & double-sided faces for soft bodies; compound shapes on `CharacterVirtual`; `QuadTree` heap fallback on deep queries; LoongArch FP-contraction fixes.                                                                                                                                                                                                                                   |
| **`v5.5.0`** | `2025-12-28` | `JPH_TRACK_SIMULATION_STATS` per-body profiling; `RagdollSettings::CalculateConstraintPriorities`; `JPH_DEFAULT_ALLOCATE_ALIGNMENT`; Visual Studio 2026 support.                                                                                                                                                                                                                                       |
| **`v5.6.0`** | `2026-07-11` | **GPU compute interface** (DX12/Vulkan/Metal/CPU fallback) + GPU Cosserat-rod hair; **new average-contact-point friction model** (15% faster, 40% less memory on Pyramid test; up to 40% faster / 70% less memory scene-dependent); **RISC-V RVV SIMD**; **glTF `KHR_physics_rigid_bodies`** motors; ARM64/x64 double-precision determinism fix; dropped UWP, Win ARM32, and pre-VS2022/Clang16/GCC12. |
| **`v5.7.0`** | `2026-11-14` | **Removed `PhysicsSettings::mDeterministicSimulation`** (simulation is now **always deterministic**); immutable GitHub release with JSON release attestation; Samples app runs on **Android & iOS**; 64-bit `ObjectLayer`; Mali Vulkan non-cached host memory fallback; fixed MSVC 14.52 `/fp:fast` `Quat` corruption and Linux `JobSystemWithBarrier` `EINTR`/wait race.                              |

**Bottom line for ROC Arcade (`#28437`)**: For 2D/2.5D retro cartridges, Jolt is heavier than needed (`EAllowedDOFs::Plane2D` works, but **Rapier 0.30** or **Box2D v3** fits 2D far more cleanly in pure Rust/C11). For **3D arcade cartridges, Godot 4.x host targets, or Zig/C++ hosts** needing vehicles, ragdolls, soft bodies, and CI-verified 14-target cross-platform determinism (including WASM32/WASM64), Jolt `v5.7.0` is the strongest MIT-licensed 3D physics engine available.

## 2. Core Architecture & Concurrency Model

Jolt's architecture is designed around **concurrent world access outside `PhysicsSystem::Update`** without double-buffering the entire world ([JoltPhysics Architecture](https://github.com/jrouwe/JoltPhysics/blob/master/Docs/Architecture.md)):

- **Lock-Free Broad-Phase QuadTree (`BroadPhaseQuadTree`)**: Uses 4-wide SIMD AABB nodes partitioned by `BroadPhaseLayer` (e.g., `BP_NON_MOVING` vs. `BP_MOVING`). Moving bodies expand AABBs lock-free; a tight replacement tree is rebuilt in the background during `PhysicsSystem::Update` and atomically swapped in. Batch insertion (`AddBodiesPrepare` / `AddBodiesFinalize`) prevents tree degeneration (`std::abort` if internal nodes exhaust).
- **Hashed Mutex Array & `BodyID` Generation Counters**: `BodyInterface` provides locking (`MutexArray` hashed by `BodyID`) and lock-free variants; `BodyLockMultiRead`/`BodyLockMultiWrite` enforce canonical lock ordering to avoid deadlocks. `NarrowPhaseQuery` locks a body only long enough to capture a ref-counted `TransformedShape` snapshot, then executes GJK/EPA outside locks.
- **Job-Graph Sequential Impulse Solver & `LargeIslandSplitter`**: Islands are rebuilt lock-free every step in $O(N)$ time, solved in parallel via Symplectic Euler + warm-started Sequential Impulse (using a double-buffered lock-free contact cache). Islands exceeding `LargeIslandSplitter::cLargeIslandTreshold` are greedily graph-colored into body-disjoint constraint batches so even a single giant stack parallelizes across cores.
- **2026 Average-Contact-Point Friction (`v5.6.0`)**: Replaces per-contact-point friction with 2 linear + 1 angular constraint evaluated at the average contact point—eliminating first-contact-point bias while cutting Pyramid-test memory by 40% and runtime by 15%.
- **Big Worlds (`JPH_DOUBLE_PRECISION`)**: Stores positions as `double` while dropping to `float` relative to a query-local `base offset`, limiting double-precision overhead to **5–10%** (vs. >2x for naive all-double builds).

## 3. Cross-Platform Determinism, Rollback & Failure Modes

With `v5.7.0`, single-platform determinism is **always on** (`mDeterministicSimulation` removed). Enabling CMake's **`CROSS_PLATFORM_DETERMINISTIC`** adds ~**8%** overhead and is CI-verified on every build across **14 compiler/OS/ISA targets**: Windows MSVC (x64 AVX2, x86 SSE2), macOS Clang (ARM64 NEON), Linux Clang/GCC (x64 AVX2, ARM64 NEON, ARM32, RISC-V 64, RISC-V RVV, PPC64LE, LoongArch64), and **WASM32 & WASM64 Emscripten (Node.js)** ([JoltPhysics Architecture](https://github.com/jrouwe/JoltPhysics/blob/master/Docs/Architecture.md)).

Critical determinism and safety failure modes for rollback netplay (`GGRS`/GGPO):

1. **Non-Deterministic Query & Callback Ordering**: `BroadPhaseQuery` results, `NarrowPhaseQuery` hit order, `GetActiveBodies()`, and multithreaded `ContactListener` callbacks are **not** deterministically ordered. Any gameplay logic branching on them must collect and sort deterministically (e.g., by `BodyID`).
2. **Compiler & STL Traps**: Host code must compile with `/fp:precise` / `-ffp-model=precise` and `-ffp-contract=off` (MSVC 14.52 `/fp:fast` broke `Quat` math before `v5.7.0`), maintain consistent FPU rounding + DAZ/FTZ flags, and avoid `std::sin`/`cos`, `std::sort`, `std::push_heap`, and `std::hash` in favor of Jolt's `Sin`/`Cos`/`QuickSort`/`BinaryHeapPush`/`Hash`.
3. **Rollback `SaveState` / `RestoreState` Limitations**: `PhysicsSystem::SaveState` snapshots only simulation-mutated state (positions, velocities, contact cache); it does **not** track runtime property edits (e.g., `SetFriction`) or body/constraint additions/removals across rollback frames. Netplay hosts must either keep `BodyID`s stable via `BodyInterface::CreateBodyWithID` (removing/re-adding instead of destroying) or replay structural mutations manually, and filter static/sleeping bodies via `StateRecorderFilter`.
4. **Untrusted Binary Deserialization Crash Surface**: Jolt explicitly warns that `RestoreBinaryState` performs **zero structural validation** for speed and `ObjectStreamIn` does not bound array sizes—corrupted or adversarial blobs will crash or OOM. Never load untrusted cartridge/replay blobs without a prior BLAKE3 checksum or signature check.
5. **CCD Time Stealing & Ghost Collisions**: `EMotionQuality::LinearCast` uses time stealing (stopping a fast body at first impact for the rest of the step) and can miss fast-rotating long shapes. Triangle meshes require `mEnhancedInternalEdgeRemoval` + shared edges inside a `StaticCompoundShape` to suppress ghost collisions.

## 4. Cross-Platform, Wasm, Android & Language Bindings

- **WebAssembly (`JoltPhysics.js`)**: Official Emscripten port (`jrouwe/JoltPhysics.js`, npm `jolt-physics`) supports `-msimd128 -msse4.2` (`USE_WASM_SIMD`), custom allocators, WASM32 + WASM64 (`v5.3.0`), and cross-platform determinism matching native x64/ARM64 ([Game Physics for Web Games](https://app.cinevva.com/tutorials/game-physics-libraries)).
- **Android & iOS**: First-class CMake support (`OVERRIDE_CXX_FLAGS=NO` preserves Android NDK flags), ARM64 NEON SIMD, and as of `v5.7.0` the Samples app builds and runs natively on Android and iOS (with Mali GPU Vulkan fallback).
- **Zig / C / Rust FFI**: `zig-gamedev/zphysics` maintains a C API (**`JoltC`**) and Zig build package (`https://github.com/zig-gamedev`), while Rust crates (`jolt-physics` on Lib.rs) wrap `JoltC`—making Jolt usable from a Zig or Rust ROC Arcade host, though without Rapier's zero-FFI pure-Rust `no_std` safety.

## 5. Comparison Matrix vs. Rapier 0.30, Box3D, Avian 0.8 & Box2D v3

| Engine                    | Language / License         | Scope & Features                                                    | Cross-Platform Determinism                                   | Wasm / Rollback Ergonomics                                           | Best Fit for ROC Arcade                                  |
| :------------------------ | :------------------------- | :------------------------------------------------------------------ | :----------------------------------------------------------- | :------------------------------------------------------------------- | :------------------------------------------------------- |
| **Jolt Physics `v5.7.0`** | C++17 / MIT                | 3D rigid, soft bodies, Cosserat hair, vehicles, ragdolls, `Plane2D` | CI-verified across **14 targets** incl. WASM32/64 (~8% cost) | `StateRecorder` (manual struct/ID tracking); C++/Emscripten FFI      | 3D arcade cartridges, Godot 4.x host, Zig/C++ hosts      |
| **Rapier `0.30`**         | Pure Rust / Apache-2.0     | 2D & 3D rigid, voxels, `no_std`                                     | `enhanced-determinism` (cross-platform FP)                   | First-class `serde`/`postcard` full-world snapshots; native `wasm32` | Primary pure-Rust ROC Arcade host (2D & light 3D)        |
| **Box3D**                 | C17 / MIT                  | 3D rigid-body (Erin Catto, SIMD)                                    | Deterministic C17                                            | Lightweight C17 + `box3d-wasm`                                       | Minimal C/Zig 3D arcade physics without soft-body weight |
| **Box2D `v3`**            | C11 / MIT                  | 2D rigid-body, SIMD soft-step                                       | Multithreaded deterministic                                  | Tiny C11 / `box2d-rust`                                              | Dedicated 2D arcade physics                              |
| **Avian `0.8`**           | Pure Rust / MIT-Apache-2.0 | Bevy ECS-native 2D/3D                                               | Bevy-coupled                                                 | Best inside Bevy ECS                                                 | Bevy-based arcade tools/prototypes                       |

## 6. Verified Facts vs. Vendor Claims vs. Open Questions

- **Verified Facts**: All `v5.3.0`–`v5.7.0` release dates, API changes, `mDeterministicSimulation` removal, 14-target CI determinism matrix, `RestoreBinaryState` security warning, and `v5.6.0` friction math come directly from `jrouwe/JoltPhysics` releases and `Docs/Architecture.md`.
- **Author-Reported Benchmarks**: The `v5.6.0` numbers ("15% faster, 40% less memory for Pyramid test"; "up to 40% performance improvement and up to 70% memory reduction (scene dependent)"), `v5.3.0` mesh build speedup ("~25%"), and `CROSS_PLATFORM_DETERMINISTIC` overhead ("~8%") are author-measured on Jolt's internal `PerformanceTest` suite and should be re-measured on target Android/Wasm hardware.
- **Open Questions**: End-to-end rollback snapshot byte size and restore latency of `JoltPhysics.js` (WASM32 SIMD) vs. `rapier3d-simd` under 60 Hz GGRS 8-frame rollback on mid-tier Android/browser devices.

## 7. Related Catalog Articles (Cross-Links)

- [Rapier 0.27–0.30 (2025–2026): Rust Physics, `no_std`, Voxels, Enhanced Determinism & Serde Snapshots](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
- [Box3D C17 Deterministic Physics and Godot 4.6–4.7 GDExtension Packaging](./box3d-c17-deterministic-physics-and-godot-46-47-gdextension-packaging-2026.md)
- [Box2D v3 (2024–2026): C11 SIMD Soft-Step, Multithreaded Determinism & `box2d-rust`](./box2d-v3-2024-2026-c11-simd-soft-step-multithreaded-determinism-and-box2d-rust-2026.md)
- [Avian Physics 0.4–0.8 (2025–2026): ECS-Native Bevy 0.20, OBVH CCD Rework & Rapier Trade-Offs](./avian-physics-04-to-08-2025-2026-ecs-native-bevy-020-obvhs-ccd-rework-and-rapier-tradeoffs-2026.md)
- [Godot 4.8 (Dec 2026): Docks, Embedded 2D Editing, Texture Streaming & Android SDK Refresh](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)
- [GGRS & Wasm Deterministic Rollback Netcode (2025–2026): Safe Rust GGPO, State Checksums & Desync Debugging](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)

## 8. Primary References

1. Jorrit Rouwe — [JoltPhysics Releases (`v5.0.0`–`v5.7.0`)](https://github.com/jrouwe/JoltPhysics/releases)
2. Jorrit Rouwe — [Architecture of Jolt Physics (`Docs/Architecture.md`)](https://github.com/jrouwe/JoltPhysics/blob/master/Docs/Architecture.md)
3. zig-gamedev — [`zphysics` (Zig build package, C API `JoltC`, and bindings)](https://github.com/zig-gamedev)
4. Lib.rs — [Rust `jolt-physics` crate index](https://lib.rs/science)
5. Cinevva — [Game physics for web games (`JoltPhysics.js` vs. Rapier & Ammo.js, Jan 2026)](https://app.cinevva.com/tutorials/game-physics-libraries)
