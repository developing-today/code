# Lightyear `0.28` → `0.31.0` (Bevy `0.19`–`0.20`): `bevy_replicon`, Deterministic Late-Join Catch-Up, `aeronet` WebTransport, and `lightyear_debug` JSONL vs. `GGRS` for `ROC Arcade`

- **Lane**: Research Library Lane 1 — Games & Engines
- **Status**: Living research note (strictly additive)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary Sources**:
  - [`cBournhonesque/lightyear` GitHub Repository (live Dec 2026 state, Bevy `0.20`, Rust `1.97.1+`)](https://github.com/cBournhonesque/lightyear)
  - [`cBournhonesque/lightyear` Releases (`0.26` → `0.31.0`, Oct 21, 2026)](https://github.com/cBournhonesque/lightyear/releases)
  - [`lightyear_replication` (`0.31.0`, Oct 21, 2026) on lib.rs](https://lib.rs/crates/lightyear_replication)
  - [`lightyear_inputs_leafwing` (`0.31.0`) on Docs.rs](https://docs.rs/crate/lightyear_inputs_leafwing/latest) and [`lightyear_examples_common` (`0.31.0`) on Docs.rs](https://docs.rs/crate/lightyear_examples_common/latest)

## 1. Executive Framing: Why Lightyear `0.31.0` Complements `GGRS` in `ROC Arcade`

Our existing `ROC Arcade` multiplayer research focuses on pure deterministic peer-to-peer rollback via **`GGRS` + `Matchbox` (WebRTC)**, which is ideal for 2–4 player fighting games, shmups, and lockstep retro cartridges where every peer simulates the entire world from inputs alone. However, larger lobbies, drop-in/drop-out co-op, spectator rooms, and server-authoritative arcade modes (anti-cheat leaderboards, persistent hub lobbies, physics-heavy arenas) quickly outgrow pure lockstep P2P.

**Lightyear** (dual MIT / Apache-2.0, Rust 2024 edition, `v0.31.0` released **Oct 21, 2026** for **Bevy `0.20`** / Rust `1.97.1+`, with active Dec 2026 fixes for standalone `netcode` connect tokens `#1825` and Avian post-rollback collider cleanup `#1792`) bridges both worlds in Bevy: server-authoritative client-side prediction/rollback + snapshot interpolation, **`HostClient`** mode (client + server inside one app), and **deterministic input-only P2P + late-join snapshot catch-up**.

## 2. Release Evolution (`0.26` → `0.31.0`, Jan–Dec 2026)

| Lightyear Version              | Release Date      | Bevy Target | Key Architectural Milestones                                                                                                                                                                                                                                                                       |
| :----------------------------- | :---------------- | :---------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.26`–`0.27`**              | Jan–Jun 2026      | Bevy `0.18` | Modular workspace split under `crates/` (`io`, `inputs`, `transport`, `integration`, `deterministic`, `tools`); `aeronet` transports (WebTransport, WebSocket, Steam).                                                                                                                             |
| **`0.28.0`**                   | Jun 26, 2026      | Bevy `0.19` | **Switched replication backend to `bevy_replicon`** (removed `ReplicationGroup`); **`Tick` widened from `u16` to `u32`**; **structured `lightyear_debug` JSONL tracing**; **deterministic late-join catch-up** via one-time Replicon-filtered state snapshot; optional **LZ4 packet compression**. |
| **`0.29.0`–`0.30.1`**          | Aug–Sep 2026      | Bevy `0.19` | **Deterministic input-only P2P** (fixed peer count); `CorrectionEase` curves (`Linear`, `Smoothstep`, `EaseOutCubic`, `EaseInOutCubic`, `Exponential`); hierarchy propagation fixes; `LightyearAvianPlugin` Position/Rotation interpolation cleanup; `Persistent` marker on `ReplicationReceiver`. |
| **`0.31.0` + Dec 2026 `main`** | Oct 21 – Dec 2026 | Bevy `0.20` | Full Bevy `0.20` upgrade (Rust `1.97.1+`, `leafwing-input-manager 0.22`); Dec 2026 commits: standalone `netcode` connect-token generation without Bevy (`#1825`) and Avian stale collider removal after rollback (`#1792`).                                                                        |

## 3. Core Architecture & Design Trade-Offs

### 3.1 `bevy_replicon` Backend Migration: Gains vs. Missing Parity

In `0.28.0`, Lightyear replaced its bespoke replication layer with **`bevy_replicon`** (~25K SLoC in `lightyear_replication`), keeping Lightyear focused on prediction, interpolation, authority metadata, `RoomPlugin` spatial interest management, `ReplicateLike`/`ReplicateLikeChildren` hierarchy propagation, and zero-latency `PreSpawned::for_client` predicted spawns (e.g., projectiles).

- **Verified Gains**: Marker-specific replication rules, flexible Replicon visibility filters, and mutation/checkpoint tracking shared with the broader Bevy ecosystem.
- **Explicit Trade-Offs / Current Gaps**: Because `bevy_replicon` is **server-to-client centric**, client-to-server replication and distributed authority are now **unsupported**, `ReplicationGroup` was removed, and several legacy Lightyear features are **not yet at parity** (component-level delta compression, authority switching, per-component priority, and advanced multi-sender/receiver topologies).

### 3.2 Deterministic Replication, Late-Join Catch-Up & `u32` Ticks

- **Deterministic Late-Join Catch-Up**: Historically, joining a deterministic input-replicated match mid-game meant replaying every historical input from tick 0. Lightyear `0.28+` combines deterministic input replication with a **one-time state snapshot gated through Replicon visibility filters**, allowing late joiners (or spectators) to resume pure deterministic simulation from the snapshot tick onward.
- **Deterministic Input-Only P2P**: Supported since `0.29` without an authoritative server, **currently limited to a fixed number of peers** (verify before using for dynamic drop-in P2P lobbies).
- **`u32` Simulation Ticks**: Widening `Tick` from `u16` to `u32` removes tick-wraparound edge cases in long sessions; Replicon's tick acts strictly as a transport/checkpoint index mapped back to Lightyear's authoritative `Tick`.

### 3.3 `lightyear_debug` JSONL Tracing & Transport Stack

- **LLM- & Automation-Friendly Desync Debugging (`lightyear_tools`)**: `lightyear_debug` emits structured **JSONL** events across stable categories (`timeline`, `prediction`, `interpolation`, `input`, `sync`, `messages`, `entities`, `transport`, `components`, `manual`), explicitly designed for automated and LLM-assisted desync investigation.
- **Transport, Serialization & Compression**: Pluggable IO backends (`UDP`, `crossbeam`, and **`aeronet`** for **WebTransport**, **WebSocket**, and **Steam**), `postcard` default serialization, packet fragmentation (> ~1200B), and optional **LZ4 transport compression** (leaving packet headers uncompressed, enforcing decompressed payload limits, and respecting MTU).
- **Physics & Input Ecosystem**: First-class **`LightyearAvianPlugin`** rollback integration (with active stale-collider fixes), plus native input buffering and packet-loss redundancy for **`leafwing-input-manager` (`0.22`)** and **`bevy-enhanced-input`**.

## 4. Comparison: Lightyear `0.31.0` vs. `GGRS` + `Matchbox` for `ROC Arcade`

| Dimension                    | Lightyear `0.31.0` (`bevy_replicon` + `aeronet`)                                                                      | `GGRS` + `Matchbox` (WebRTC)                                                   |
| :--------------------------- | :-------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------- |
| **Primary Topology**         | Server-authoritative (prediction + interpolation + lag compensation), `HostClient`, plus fixed-size deterministic P2P | Peer-to-peer GGPO deterministic rollback (2–4+ peers)                          |
| **Engine Coupling**          | Tightly integrated with **Bevy `0.20`** (standalone `netcode` tokens decoupled in Dec 2026 `#1825`)                   | Engine-agnostic Rust (works with Bevy, SDL3, Sokol, Wasm-4, or pure-Roc hosts) |
| **Browser / Wasm Transport** | **WebTransport** (and WebSocket) via `aeronet`                                                                        | **WebRTC DataChannels** via `matchbox` (universal Safari/browser fallback)     |
| **Late-Join & Spectators**   | Built-in deterministic **one-time state snapshot catch-up** + `RoomPlugin` visibility filters                         | Must build custom state-snapshot sync outside `GGRS`                           |
| **Desync Debugging**         | Structured **`lightyear_debug` JSONL** across timeline/prediction/rollback/transport                                  | BLAKE3 frame state checksums + byte-diff harnesses                             |

## 5. Cross-Platform, Wasm, and Concrete `ROC Arcade` / `Fleet` Relevance

- **Wasm & Browser Caveat**: Lightyear targets Wasm primarily via **WebTransport** (`aeronet`), which works cleanly in Chromium/Firefox (and Safari 26.4+), whereas WebRTC (`Matchbox`/`str0m`) remains broader for legacy/NAT-traversed P2P browsers without a dedicated WebTransport server certificate.
- **`ROC Arcade` Routing Rule**:
  - Keep **`GGRS` + `Matchbox`** (or pure-Roc input-log rollback) for engine-agnostic, 2–4 player deterministic arcade cartridges and non-Bevy (`SDL3`/`Sokol`/`Flecs`) hosts.
  - Adopt **Lightyear `0.31.0`** for **Bevy `0.20`-hosted `ROC Arcade` lobbies, drop-in co-op/spectator modes, and `Fleet`-hosted authoritative servers**—leveraging `HostClient` for zero-infra LAN/single-player-to-multiplayer parity, standalone `netcode` connect tokens (`#1825`) for `id`/`Launchpad` matchmaking auth without pulling Bevy into auth services, and **`lightyear_debug` JSONL** traces inside automated CI desync tests.

## 6. Related Catalog Notes

- [Bevy 0.16 to 0.20: ECS Relationships, GPU-Driven Rendering, Solari, and Feature Collections](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
- [Bevy 0.19: BSN, Resources as Components, GPU Clustering, and `bevy_ggrs` 0.22](./bevy-019-bsn-resources-as-components-gpu-clustering-and-bevy-ggrs-022-2026.md)
- [GGRS and Wasm Deterministic Rollback Netcode: Safe Rust GGPO, State Checksums, and Byte-Diff Desync Debugging](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)
- [GGRS and Matchbox: Deterministic Rollback Netcode over WebRTC for Rust and Wasm](./ggrs-and-matchbox-deterministic-rollback-netcode-over-webrtc-for-rust-and-wasm-2026.md)
- [Rapier 0.27 to 0.30: Rust Physics, `no_std`, Voxels, Enhanced Determinism, and Serde Snapshots](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
- [Flecs `v4.1` → `v4.2`: C99 Archetype ECS, Non-Fragmenting Hierarchies, Reactive Flecs Script, Flecs Shell, and Wasm](./flecs-v41-to-v42-2025-2026-c99-archetype-ecs-non-fragmenting-hierarchies-reactive-script-shell-and-wasm-for-roc-arcade-2026.md)
