---
created: 2026-12-23
last-modified: 2026-12-28
revision: 2
---

# ECS Archetype Rollback (Snapshot-Friendly State)

- **Status:** `r2 — Promoted Deep Research Article`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#29321`, `#28659`, `#28438`, `#27692`, `#20785`
- **Related Entries:** [`deterministic-replay-overlays.md`](deterministic-replay-overlays.md), [`zkvm-lockstep-replay-formats.md`](zkvm-lockstep-replay-formats.md), [`crdts-vs-operational-transform.md`](crdts-vs-operational-transform.md)
- **Last Updated:** `2026-12-28`

## 1. Overview & Motivation

Archetype-based Entity-Component Systems (ECS) group entities sharing an identical component signature into contiguous Structure-of-Arrays (SoA) tables. Pairing contiguous archetype tables with a deterministic fixed-timestep simulation loop makes **ring-buffer state snapshots and GGPO-style rollback netcode** fast enough for 60 Hz real-time multiplayer and instant replay scrubbing.

Unlike traditional lockstep networking—which stalls local input whenever a remote peer's packet is late—rollback netcode advances immediately using local inputs and predicted remote inputs. When actual remote inputs arrive and diverge from prediction, the engine rewinds to the last confirmed snapshot, applies the corrected inputs, and re-simulates silently to the current visible frame before rendering.

## 2. Architecture, Mechanics & State Models

### 2.1 Request-Driven Rollback Loop (`GGRS` & `bevy_ggrs`)

Modern Rust rollback engines (`ggrs` v0.13.0 and `bevy_ggrs` v0.22.0) replace GGPO's C++ callback hooks with a pull-based request list returned by `session.advance_frame()`:

1. **Normal Frame (No Divergence):** Produces `SaveGameState` followed by `AdvanceFrame`.
2. **Misprediction / Rollback Frame:** Produces a single `LoadGameState` to rewind the ECS world to the divergence frame, followed by a tight loop of `AdvanceFrame` + `SaveGameState` pairs re-simulating up to the current frame without rendering intermediate frames.
3. **Snapshot Queue & Confirmation:** Snapshot depth is synchronized to `MaxPredictionWindow` (typically 8–12 frames at 60 Hz). As remote inputs are confirmed (`ConfirmedFrameCount`), older snapshots are pruned from the ring buffer.

### 2.2 Entity Identity & Snapshot Reconciliation (`bevy_ggrs` Model)

A core architectural pitfall in archetype ECS rollback is that engine `Entity` IDs are recycled across despawn/respawn cycles, breaking cross-frame references during rewind. `bevy_ggrs` solves this with three structures:

- **`Rollback` Marker + `RollbackId`:** Adding `Rollback` to an entity triggers an `on_add` hook assigning an immutable `RollbackId` that remains constant across despawn/respawn cycles.
- **`RollbackOrdered`:** A resource tracking a stable, insertion-ordered list of every `RollbackId` ever seen so per-entity state hashes are 100% order-deterministic across peers.
- **Three-Way Load Reconciliation (`RollbackEntityMap`):** On `LoadWorld`, entities present in both current world and snapshot record a `current -> snapshot` ID mapping; entities only in the snapshot are freshly spawned with their original `RollbackId`; entities only in the current world are despawned; and `LoadWorldSystems::Mapping` rewrites any stale `Entity` references held inside components or resources.

### 2.3 Snapshot Strategy & Storage Comparison

| Strategy                                                | Mechanism                                                            | Speed & Memory Profile                              | Best Fit                                                                 |
| :------------------------------------------------------ | :------------------------------------------------------------------- | :-------------------------------------------------- | :----------------------------------------------------------------------- |
| **`Copy` Strategy** (`rollback_component_with_copy`)    | Flat bitwise copy of `Copy` component columns / resources            | Fastest; minimal allocation overhead                | Positions, velocities, timers, fixed-point physics state, `FrameCount`   |
| **`Clone` Strategy** (`rollback_component_with_clone`)  | Typed `.clone()` per registered component                            | Moderate; supports heap-backed fields               | `Transform`, small bounded inventories/structs                           |
| **Reflect + `FromWorld`**                               | Dynamic reflection-based snapshot/restore                            | Slowest; highest CPU overhead                       | Rapid prototyping or dynamic editor-driven components                    |
| **Pure Value / Arena Snapshot** (Roc / SoA flat buffer) | Contiguous immutable value or `memcpy` over fixed-capacity SoA arena | Predictable O(live bytes); zero pointer-graph fixup | Pure-functional `ROC Arcade` simulations & deterministic Wasm cartridges |

### 2.4 Desync Detection & Time Isolation

- **Periodic Checksums (`DesyncDetection::On { interval }`):** During `SaveWorldSystems::Checksum`, registered component plugins hash their state (e.g., via `seahash`) into `ChecksumPart` entries, XORing them into a single frame `Checksum` forwarded to GGRS (`cell.save(frame, None, checksum)`). Peers compare checksums and raise `GgrsEvent::DesyncDetected` (or `SyncTestMismatch` in local `SyncTest` sessions) the instant divergence occurs.
- **Rolled-Back Clock Isolation:** Inside `GgrsSchedule`, `bevy_ggrs` swaps the default `Time<()>` with `Time<GgrsTime>` so simulation systems always observe deterministic rolled-back time, restoring `Time<Virtual>` once `AdvanceWorld` finishes.

## 3. Trade-Offs & Failure Modes

### Architectural Trade-Offs

- **Archetype SoA vs. Sparse-Set ECS:** Archetype tables make full-column `memcpy` snapshots and cache-linear simulation loops fast, but frequent component add/remove churn triggers row migrations. Sparse-set ECSs handle structural churn cheaply at the cost of less compact snapshot layouts.
- **Full-Frame Snapshot vs. Keyframe + Input Replay:** Keeping an 8–12 frame ring buffer works well for small-to-medium entity counts, but massive dynamic grids (falling-sand, voxel terrains, particle sims) blow out per-frame RAM unless paired with dirty-page/chunk bitmaps or periodic keyframes plus input-log replay.
- **Sync Polling (`ggrs`) vs. Async I/O (`backroll-rs`):** `ggrs` keeps the simulation loop simple and transport-agnostic (UDP, WebRTC via `matchbox`), whereas `backroll-rs` moves network I/O onto a multithreaded async task pool with XOR+RLE input compression—though `backroll-rs` has seen far less recent upstream activity than `ggrs` / `bevy_ggrs`.

### Failure Modes

1. **Unregistered Component / Resource Leakage:** Forgetting to register even one gameplay-affecting component or resource (such as a cooldown timer, RNG state, or collision cache) causes silent desyncs the first time a rollback occurs.
2. **Non-Deterministic Iteration & Floating-Point Drift:** Iterating over randomized `HashMap`s (`RandomState`), relying on system-clock `Instant::now()`, or mixing non-deterministic SIMD/FMA floating-point paths across x86_64/ARM64/Wasm breaks cross-platform lockstep determinism.
3. **Stale `Entity` References After Respawn:** Components storing raw `Entity` handles (e.g., `Target(Entity)`) will point at the wrong entity after a rollback unless remapped via `RollbackEntityMap` or indexed by stable `RollbackId`s.
4. **Audio/VFX Re-Triggering on Re-Simulation:** Triggering sound effects or particle bursts inside the rolled-back `AdvanceWorld` schedule causes stuttering double-triggers during multi-frame rollbacks; presentation effects must diff confirmed vs. predicted state outside the rollback loop.

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm & Browser P2P:** `ggrs` and `bevy_ggrs` run on `wasm32` by swapping raw UDP sockets for WebRTC data channels (e.g., `matchbox` sockets) and avoiding `std::time::Instant` panics (using `web-time` instead of unmaintained `instant`).
- **Cross-Architecture Determinism (x86_64 Desktop, ARM64 Android, Wasm):** Because `arm64-v8a` Android devices, `x86_64` desktops, and Wasm runtimes can differ in transcendental math (`sin`/`cos`) and FMA rounding, cross-platform `ROC Arcade` rollback games should prefer fixed-point integer math or deterministic software math libraries and verify parity via automated `SyncTest` runs.
- **Android Thermal & Battery Budget:** Re-simulating 8–12 frames inside a single 16.6 ms mobile frame budget can cause frame drops on mid-range Android CPUs if `Clone`/reflection snapshots allocate heavily; `Copy`-only SoA buffers or flat Roc state structs keep mobile rollback re-simulation sub-millisecond.

## 5. Epistemic Classification

### Verified Facts

- `gschup/ggrs` (`v0.13.0`, MIT/Apache-2.0) implements a pull-based GGPO rollback request loop in Rust supporting P2P, spectator, and `SyncTest` sessions, with Wasm support via `matchbox` WebRTC sockets (`github.com/gschup/ggrs`).
- `gschup/bevy_ggrs` (`v0.22.0` targeting Bevy `^0.19` and `ggrs ^0.13.0`) snapshots only explicitly registered components/resources (`Copy`, `Clone`, or `Reflect + FromWorld` strategies), maintains stable entity identity across despawn/respawn via `Rollback`, `RollbackId`, `RollbackOrdered`, and `RollbackEntityMap`, isolates simulation time via `Time<GgrsTime>`, and XOR-aggregates per-type `seahash` checksums for `DesyncDetected` / `SyncTestMismatch` (`github.com/gschup/bevy_ggrs/blob/main/docs/architecture.md`, `crates.io/crates/bevy_ggrs/dependencies`).
- `HouraiTeahouse/backroll-rs` implements pure-Rust GGPO rollback with async task-pool I/O and XOR+RLE input compression (`github.com/HouraiTeahouse/backroll-rs`).

### Vendor / Author Claims

- `bevy_ggrs` docs note that `Copy` snapshots have minimal overhead while `Reflect + FromWorld` is the slowest strategy, and warn that without registered component checksums, desync detection only compares entity counts.
- `ggrs` maintainers describe the core multi-player and spectator functionality as stable.

### Open Questions & Speculation

- Whether pure-functional Roc game states in `ROC Arcade` (where immutable state values naturally snapshot in O(1) via structural sharing or flat record copy) outperform Bevy's archetype-table cloning for 2D arcade games, or hit GC/refcount pressure under 8-frame rollback bursts.
- Exact per-frame checksum cost and bandwidth overhead when tunneling `ggrs`-style input packets over `id`'s Iroh QUIC datagrams vs. raw UDP/WebRTC.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`id`:** Directly governs `id.run/v1` snapshot-restore contracts (`hasSnapshotRestore` in `pkgs/id-explorer/src/store.mjs` and `pkgs/id/scripts/roc_kit_catalog.py`), enabling deterministic replay overlays (`#28438`), instant replay scrubbing, and future Iroh-datagram P2P rollback sessions.
- **`Roc`:** Pure Roc game simulation packages (`pkgs/id/packages/*`) inherently separate deterministic `step(state, input) -> state` transitions from rendering/audio side effects—mapping cleanly onto GGPO/GGRS `SaveGameState`/`LoadGameState`/`AdvanceFrame` semantics without needing `RollbackEntityMap` pointer fixups when game state uses stable integer IDs and fixed-point math.
- **`Launchpad`:** Can run headless `SyncTest`-style rollback determinism checks (comparing frame checksums across `x86_64`, `arm64`, and `wasm32` builds) as a quality badge before publishing multiplayer `ROC Arcade` titles.
- **`Super` & `Fleet`:** `Fleet` CI runners can execute deterministic replay verification against recorded input transcripts (`#28438`) and report desync/checksum mismatches to `Super` before releases ship.

## 7. Primary Citations

- [GitHub — `gschup/bevy_ggrs` (Bevy Plugin for GGRS P2P Rollback)](https://github.com/gschup/bevy_ggrs)
- [GitHub — `gschup/bevy_ggrs` `docs/architecture.md` (Snapshot Storage, `RollbackId`, `RollbackEntityMap`, Checksums)](https://github.com/gschup/bevy_ggrs/blob/main/docs/architecture.md)
- [GitHub — `gschup/bevy_ggrs` `examples/box_game/box_game_p2p.rs` (`DesyncDetection`, `Copy`/`Clone` Rollback)](https://github.com/gschup/bevy_ggrs/blob/main/examples/box_game/box_game_p2p.rs)
- [crates.io — `bevy_ggrs` `v0.22.0` Dependencies (`bevy ^0.19`, `ggrs ^0.13.0`, `seahash`)](https://crates.io/crates/bevy_ggrs/dependencies)
- [GitHub — `gschup/ggrs` (Rust GGPO Rollback Networking)](https://github.com/gschup/ggrs)
- [GitHub — `HouraiTeahouse/backroll-rs` (Async Rust GGPO Rollback)](https://github.com/HouraiTeahouse/backroll-rs)
- Internal Repository Cross-Links: [`deterministic-replay-overlays.md`](deterministic-replay-overlays.md), [`zkvm-lockstep-replay-formats.md`](zkvm-lockstep-replay-formats.md), [`crdts-vs-operational-transform.md`](crdts-vs-operational-transform.md)

## Change log

- r1 (2026-12-23): Starter draft created during Pass 3 recursive exploration under `#29321` / `#28659` (pending dedicated research run).
- r2 (2026-12-28): Promoted to full deep research article covering `GGRS`/`bevy_ggrs` rollback schedules, `RollbackId`/`RollbackEntityMap` reconciliation, `Copy`/`Clone`/Reflect snapshot strategies, checksum desync detection, Wasm/Android determinism, epistemic separation, and platform relevance (`Refs #20785`, `#29321`, `#28659`, `#28438`, `#27692`).
