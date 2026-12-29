# Box3D C17 Deterministic Physics & Replay for ROC Arcade

- **Slug**: `box3d-c17-deterministic-physics-and-replay-for-roc-arcade-starter`
- **Category**: Deterministic Physics & Multi-Platform Packaging
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Related Items**:
  - [Box3D (C17 Deterministic 3D Physics) & Godot 4.6–4.7 Multi-Platform GDExtension Packaging (2026)](./box3d-c17-deterministic-physics-and-godot-46-47-gdextension-packaging-2026.md)
  - [Box2D v3 (2024–2026): C11 SIMD, Soft-Step, Multithreaded Determinism & box2d-rust](./box2d-v3-2024-2026-c11-simd-soft-step-multithreaded-determinism-and-box2d-rust-2026.md)
  - [Godot 4.5 to 4.6: Jolt Physics, LibGodot, AccessKit & Android (2026)](./godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026.md)
  - [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
  - [BizHawk 2.10–2.11.1 & Waterbox Determinism, BK2/TAStudio & Lua Automation for ROC Arcade](./bizhawk-210-to-2111-and-dec-2026-dreamcast-waterbox-determinism-bk2-tastudio-greenzone-and-lua-automation-for-roc-arcade-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Erin Catto's **Box3D** (`erincatto/box3d`, MIT-licensed portable **C17**) and its Godot 4.6–4.7 GDExtension wrapper **`box3d-godot`** (`Stink-O/box3d-godot`, `v0.7.0`) provide a concrete architectural blueprint for **ROC Arcade's** deterministic simulation and multi-platform native/Wasm packaging contracts ([erincatto/box3d](https://github.com/erincatto/box3d), [Stink-O/box3d-godot](https://github.com/Stink-O/box3d-godot)):

1. **Replay-First Simulation Contract**: Box3D treats **cross-platform determinism** and **recording & replay** (`.b3rec`) as first-class kernel features rather than bolted-on engine wrappers, turning nondeterministic physics bugs into reproducible regression fixtures ([Box3D Overview](https://tundrabit.com/posts/box3d-open-source-physics-engine)).
2. **Schema Versioning Discipline (`v0.7.0` Breakage Lesson)**: When upstream Box3D removed per-body motion locks in favor of `Box3DMotionLockJoint`, it bumped the snapshot/recording schema and **hard-refused** `.b3rec` files from `<= 0.6.0` ([Stink-O/box3d-godot](https://github.com/Stink-O/box3d-godot)). ROC Arcade golden replays and rollback state snapshots must carry explicit format/ABI version headers and CI migration checks.
3. **5-Platform Prebuilt Artifact Gate**: `box3d-godot` packages prebuilt binaries for **Windows, Linux, macOS, Android, and Web** inside a single `addons/box3d/` release archive—highlighting the exact debug/release matrix and 64-bit vs. `wasm32` determinism verification gates ROC Arcade host shells need before publishing.

## 2. History & Evolution

Box3D emerged in mid-2026 from production requirements on _The Legend of California_, a server-authoritative open-world game requiring falling trees, ragdolls, voxels, doors, and large entity counts where Unreal Engine's native physics created friction ([Box3D Overview](https://tundrabit.com/posts/box3d-open-source-physics-engine)). Its codebase evolved through a home version of Valve's Rubikon physics design before converging on Box2D v3's portable C data-oriented architecture—keeping 2D and 3D APIs, graph coloring, soft-step solving, and deterministic replay loops structurally aligned.

By late 2026, community wrappers such as `Stink-O/box3d-godot` (`v0.7.0`, synced to upstream commit `c49bcc6`) and `SifuInTheShell/Box3D_Demo` (Godot 4.7 demo featuring fracturing trees, propagating fire, breaking glass, and interactive water) demonstrated Box3D running across tens of thousands of bodies with live side-by-side toggling against Godot Physics and Jolt ([SifuInTheShell/Box3D_Demo](https://github.com/SifuInTheShell/Box3D_Demo), [Stink-O/box3d-godot](https://github.com/Stink-O/box3d-godot)).

## 3. Architecture, Mechanics & State Models

### 3.1 Box3D Core Kernel Mechanics

| Subsystem              | Box3D Implementation                                                                                                                                                                              | Determinism / Replay Relevance                                                                               |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| **Language & ABI**     | Portable **C17** core library (MIT); C++20 only for sample harness                                                                                                                                | Clean C-ABI boundary for Rust/Zig/Roc FFI hosts without C++ ABI/vtable friction                              |
| **Solver & Islands**   | Data-oriented **soft-step solver**, **graph-colored multithreaded contact islands**, island sleep                                                                                                 | Graph coloring ensures deterministic constraint solve order regardless of worker thread scheduling           |
| **Precision & Scale**  | Large-world support using **`double`** positions; wide SIMD (`SSE2`, `AVX2`, `Neon AArch64`)                                                                                                      | `BOX3D_DISABLE_SIMD` compile flag provides a scalar reference baseline to audit SIMD rounding drift          |
| **Collision & Joints** | Convex hulls, capsules, spheres, triangle meshes, height fields, baked compounds, CCD; `Hinge`, `Slider`, `Distance`, `Ball`, `Fixed`, `Motor`, `Wheel`, `Parallel`, `MotionLock`, `Mover` joints | `v0.7.0` replaced per-body locks with fixed rotation + `Box3DMotionLockJoint`, unifying constraint state     |
| **Character & Tasks**  | `Box3DDynamicCharacter` (dynamic capsule on a pogo spring) & pull-model task API                                                                                                                  | Pull-model task scheduling integrates cleanly with external host threadpools (e.g., `rayon` or `id` runtime) |

### 3.2 Replay-First Simulation & Pacing Patterns

- **Versioned Snapshots & `.b3rec` Recordings**: `box3d-godot` exposes an in-engine recorder panel alongside solver tuning and a live engine switcher (Box3D vs. Godot Physics vs. Jolt). When upstream changed body-lock representation in `0.7.0`, incompatible older `.b3rec` recordings were rejected cleanly rather than silently desyncing ([Stink-O/box3d-godot](https://github.com/Stink-O/box3d-godot)).
- **Frame-Budgeted Fracture Queues**: `Box3D_Demo` paces scene-wide destruction through a global fracture queue (spreading shard spawns over ~1 second) and caps cosmetic wedge shards globally with a tagged causal ledger—preventing single-frame allocation spikes that would blow ROC Arcade's 16.6 ms (60 Hz) or 8.3 ms (120 Hz) frame budget ([SifuInTheShell/Box3D_Demo](https://github.com/SifuInTheShell/Box3D_Demo)).
- **High-Refresh-Rate Interpolation Hygiene**: `box3d-godot` v0.7.0 added Scene-dock warnings when Godot's legacy physics jitter fix conflicts with physics interpolation on 120 Hz+ displays, eliminating trailing ghost artifacts on wheels, ropes, and debug overlays.

## 4. Trade-Offs & Failure Modes

- **Upstream 64-Bit Only Constraint vs. `wasm32`**: Upstream `erincatto/box3d` explicitly states _"Box3D only supports 64-bit desktop platforms. 32-bit builds, such as Win32, are not supported"_ ([erincatto/box3d](https://github.com/erincatto/box3d)). While `box3d-godot` ships a Web artifact in its 5-platform zip, running Box3D on 32-bit WebAssembly (`wasm32`) requires validating pointer-size assumptions, alignment, and SIMD behavior (`wasm128` vs. `BOX3D_DISABLE_SIMD`) in CI.
- **Silent Replay Breakage on Constraint Refactors**: Removing per-body locks (`v0.7.0`) proved that even minor constraint-model cleanups invalidate binary snapshot compatibility; golden replay suites must pin engine commit SHAs and treat schema bumps as explicit migration milestones.
- **Single-Axis Rotation Lock Removal**: In `v0.7.0`, locking exactly one rotation axis via legacy body flags is no longer supported (warns and is ignored); callers must construct explicit `Box3DMotionLockJoint` constraints.
- **Debug vs. Release Packaging Drift**: Shipping prebuilt multi-platform extensions without verifying both debug and release targets (`template_debug` + `template_release`) across Windows, Linux, macOS, Android, and Web causes silent export failures only discovered when users package games.

## 5. Cross-Platform, Wasm & Android Implications

- **Android (`arm64-v8a`)**: AArch64 Android is 64-bit with mandatory NEON, matching Box3D's `Neon (AArch64)` SIMD path cleanly. Release packaging must still enforce 16 KiB ELF `PT_LOAD` alignment (`-z max-page-size=16384`) for Android 15+/16+ Play compliance.
- **Web (`wasm32`)**: Because upstream targets 64-bit desktop and relies on `SSE2`/`AVX2`/`Neon`, Web builds must either compile with `BOX3D_DISABLE_SIMD` (measuring throughput loss on large piles) or audit Emscripten `wasm128` SIMD translation against native x86-64/ARM64 golden `.b3rec` hashes to confirm bit-exact determinism.
- **Headless CI Verification**: `Box3D_Demo` demonstrates headless settle testing (`godot --headless --path game res://scenes/test/settle_test.tscn`), a pattern ROC Arcade can mirror with headless Rust/Roc CI runners asserting identical final state hashes across Linux x86-64, macOS ARM64, and Wasm.

## 6. Evidence Classification

### Verified Facts

- `erincatto/box3d` is MIT-licensed portable C17 (C++20 samples), supports 64-bit platforms only (no Win32), uses `SSE2`/`AVX2`/`Neon` SIMD (disableable via `BOX3D_DISABLE_SIMD`), and ships cross-platform determinism plus recording/replay ([erincatto/box3d](https://github.com/erincatto/box3d)).
- `Stink-O/box3d-godot` v0.7.0 (synced to upstream `c49bcc6`) ships one `addons/box3d/` zip for Windows, Linux, macOS, Android, and Web, adds `Box3DDynamicCharacter`, `Box3DMotionLockJoint`, and `Box3DMoverJoint`, and refuses `.b3rec` recordings created with `<= 0.6.0` after upstream bumped the snapshot/recording format ([Stink-O/box3d-godot](https://github.com/Stink-O/box3d-godot)).
- `SifuInTheShell/Box3D_Demo` targets Godot 4.7 with vendored `box3d-godot`, headless settle tests, and frame-paced fracture queues ([SifuInTheShell/Box3D_Demo](https://github.com/SifuInTheShell/Box3D_Demo)).

### Vendor / Author Claims

- `Box3D_Demo` authors describe driving tens of thousands of bodies deterministically across machines in destruction and water scenes.
- Upstream/commentary notes Box3D's origin in server-authoritative open-world simulation (_The Legend of California_) and its goal of making production 3D physics portable and inspectable ([Box3D Overview](https://tundrabit.com/posts/box3d-open-source-physics-engine)).

### Speculation & Open Questions

- Bit-for-bit cross-ISA determinism between native x86-64 AVX2, ARM64 NEON, and `wasm32` (`BOX3D_DISABLE_SIMD`) under compiler FMA differences (`-ffp-contract=off`) has not yet been benchmarked inside `developing-today/code`; ROC Arcade CI must measure and verify it empirically before relying on Box3D for cross-platform rollback netplay.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Roc` Arcade (298-Game Catalog)**: For 2D arcade titles, keep pure-Roc or Box2D v3 kernels; for 3D arcade titles requiring rollback netplay or CI golden replays, Box3D's C17 ABI + pull-model task API is cleaner to bind into a Rust/Roc host than C++ engines. Mandate a versioned replay header (`magic + engine_sha + schema_ver + sim_hash`) and a 5-platform debug/release artifact gate in CI.
- **`id` & `Launchpad`**: Reuse the `Box3D_Demo` headless settle-test and causal-ledger pattern so browser/desktop arcade previews in `Launchpad` can replay bug reports deterministically from compact input/state logs.
- **`Super` & `Fleet`**: Host server-authoritative physics verification or tournament replay validation on `Fleet` Linux x86-64/ARM64 nodes using the same C17 kernel and headless settle-test harness, avoiding dual-engine drift between client and server.

## 8. Primary Citations

1. Erin Catto, _Box3D: A 3D Physics Engine for Games_, GitHub (2026): https://github.com/erincatto/box3d
2. Stink-O, _box3d-godot: Box3D for Godot (v0.7.0 Release & Multi-Platform GDExtension)_, GitHub (2026): https://github.com/Stink-O/box3d-godot
3. SifuInTheShell, _Box3D_Demo: Godot 4.7 Demo on Erin Catto's Box3D Physics_, GitHub (2026): https://github.com/SifuInTheShell/Box3D_Demo
4. Tundrabit, _Box3D Brings Box2D-Style Game Physics to Open-Source 3D_ (Jul 2, 2026): https://tundrabit.com/posts/box3d-open-source-physics-engine
