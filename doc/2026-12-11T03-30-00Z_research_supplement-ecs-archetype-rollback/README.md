# Hybrid Archetype/Sparse-Set ECS & Deterministic Rollback Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md` — §7 (ECS Performance Architecture, `IDEA-0457`: Archetype + Sparse-Set Hybrid Storage, Parallel Deterministic Fixed-Timestep Simulation, and Two-Plane Decoupling)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced engine patterns and concrete ID design annotations (`D4`–`D6`).

## 1. Archetype vs. Sparse-Set ECS Storage (`Flecs`, `Bevy`, `EnTT`)

Track D §7.2 prescribes a hybrid storage split inside `id-ecs-sim` (reusing pinned `bevy_ecs`) so long-lived spatial/simulation components iterate contiguously while high-churn per-tick tags avoid archetype fragmentation:

- **[Flecs](https://github.com/SanderMertens/flecs)** and **[Bevy ECS](https://github.com/bevyengine/bevy)**: Store entities sharing an exact component signature in dense Structure-of-Arrays (SoA) archetype tables for linear cache prefetching and SIMD-friendly iteration. Flecs further pioneers first-class **entity relationships** (`(Subject, Relation, Target)`), which map directly onto ID's non-spatial graph links (`InRoom`, `MemberOf`, `Carries`, `SubscribedTo`) for $O(\deg)$ interest filtering.
- **[EnTT](https://github.com/skypjack/entt)**: Uses sparse-set component pools (dense value array + sparse entity-ID indirection array) where adding or removing a component is $O(1)$ with zero entity table migration. Putting high-churn markers (`DirtyReplication`, `PendingIntent`, `ActiveCooldown`, `InterestChanged`) in `StorageType::SparseSet` prevents the combinatorial archetype-explosion cliff when 1,000+ players toggle transient flags every tick.

## 2. Deterministic Fixed Timestep & Rollback Netcode (`Fix Your Timestep`, `GGRS`)

Track D §7.3 enforces a 5-stage deterministic fixed-timestep pipeline decoupled from wall-clock presentation frames and asynchronous durable journal checkpoints:

- **Fixed-timestep accumulator** (Glenn Fiedler, [_Fix Your Timestep!_](https://gafferongames.com/post/fix_your_timestep/)): Separates physics/simulation step `dt` (e.g., `16.667 ms` @ 60 Hz or `50 ms` @ 20 Hz) from variable display refresh rates using an accumulator with a clamped frame-time ceiling (preventing the "spiral of death" when simulation briefly falls behind real time) plus linear interpolation between the previous and current committed states for smooth 120 Hz rendering.
- **Deterministic rollback (`GGRS`)**: [`gschup/ggrs`](https://github.com/gschup/ggrs) (Rust re-imagining of GGPO) demonstrates the exact contract required for responsive P2P action games over iroh QUIC: simulate locally with predicted remote inputs, save lightweight deterministic state snapshots per tick, and—when a late remote input disagrees with prediction—restore the snapshot for `tick_k` and deterministically re-simulate `tick_k..current_tick` in a single frame. This requires **zero arrival-order nondeterminism** (inputs sorted canonically by `(client_entity_id, input_seq)`) and **canonical BLAKE3 state checksums** to detect desyncs immediately.

## 3. Concrete ID Design Annotations (`D4`–`D6`)

- **D4 — Enforce strict `Table` vs. `SparseSet` placement lint/convention in `id-ecs-sim`**: Require every transient per-tick tag or replication marker to declare `StorageType::SparseSet`, reserving `Table` strictly for stable entity components (`Transform`, `Velocity`, `Health`, `SpatialCell`, `OwnerPrincipal`). Measure archetype count under 1,000-player churn in the §7.6 benchmark suite and fail if archetypes grow unboundedly.
- **D5 — Clamp accumulator catch-up steps per tick to prevent spiral-of-death**: When a hosted ECS world experiences a GC or I/O jitter spike, clamp catch-up simulation substeps (e.g., max 4 steps per host wakeup) and emit a backpressure/dilation metric rather than letting catch-up loops starve Stage 4 replication and Stage 5 async checkpointing.
- **D6 — Decouple Stage 3 simulation from Stage 5 durable journal commits via `CausalBoundaryEvents`**: Never call synchronous `store.append()` inside per-frame movement ticks (which caps throughput at ~193 appends/s per Track D §7.1). Emit durable journal entries only on causal boundary events (trades, joins, revokes, match outcomes, periodic CoW snapshots), allowing 60 Hz simulation + GGRS-style rollback at full RAM speed.

## 4. Verified Primary Sources

- Flecs Entity Component System: <https://github.com/SanderMertens/flecs>
- Bevy Engine (`bevy_ecs`): <https://github.com/bevyengine/bevy>
- EnTT Sparse-Set ECS: <https://github.com/skypjack/entt>
- Glenn Fiedler, _Fix Your Timestep!_: <https://gafferongames.com/post/fix_your_timestep/>
- GGRS (Rust Rollback Networking SDK): <https://github.com/gschup/ggrs>
