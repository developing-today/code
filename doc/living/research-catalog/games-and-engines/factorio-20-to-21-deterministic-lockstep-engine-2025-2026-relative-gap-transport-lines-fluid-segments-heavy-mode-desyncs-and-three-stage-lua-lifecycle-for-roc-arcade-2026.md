# Factorio `2.0`–`2.1` Deterministic Lockstep Engine (2024–2026): Relative-Gap Transport Lines, Multithreaded Line Groups, Segment Fluids, Heavy-Mode Desync Forensics & Three-Stage Lua Lifecycle for ROC Arcade

- **Category:** Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Lane / Series:** Research Library Lane 1 — `research-library-lane1-b251-v1`
- **Researched:** 2027-01-02 (covers Factorio `2.0` Space Age through `2.1` / `2.1.28`, stable Oct 23, 2026)
- **Tracking:** `Refs #20785`, `#28437`

## Executive Summary

Wube Software's **Factorio** (`2.0` Space Age released Oct 21, 2024; `2.0.77` Jun 22, 2026; [`2.1` experimental Jun 26, 2026 via FFF #444](https://store.steampowered.com/news/?feed=steam_community_announcements&appids=427520&appgroupname=Factorio&enddate=1801468800) and [stable Oct 23, 2026 as Wube's final major update](https://www.doomhosting.com/blog/factorio-2-1-release-date-last-major-update-june-2026); API [`v2.1.28`](https://lua-api.factorio.com/latest/)) is one of the highest-scale production demonstrations of **cross-architecture deterministic lockstep simulation** in games. Rather than streaming entity transforms over the network, every client and headless server executes the exact same 60-UPS (`1/60 s` tick) simulation from synchronized player input actions—allowing hundreds of players and tens of thousands of active factory entities to stay in sync across x86-64 and ARM (Apple Silicon / Nintendo Switch) hardware.

For **ROC Arcade (`#28437`)** and `doc/roc-arcade-program/`, Factorio's engine offers four directly transferable architectural blueprints: (1) integer fixed-point kinematics (`1/256` tile resolution) paired with **relative-gap transport lines** (`O(1)` terminal-gap updates instead of `O(N)` per-item updates), (2) **dependency-partitioned deterministic multithreading** via non-interacting transport line groups, (3) **segment-based fluid aggregation** (`2.0.7` / FFF #416) replacing chaotic per-tile diffusion, and (4) **first-class desync forensics** (`--heavy` / `/toggle-heavy-mode`, `/c game.force_crc()`, and paired `desynced-level` vs. `reference-level.zip` dumps) combined with a strict three-stage mod lifecycle that prevents startup state from leaking into runtime ticks.

## Core Simulation Architecture & Determinism Invariants

- **Fixed-point belt kinematics (`1/256` tile, 60 UPS):** As documented on the [Official Factorio Wiki (`Transport belts/Physics`)](https://wiki.factorio.com/Transport_belts/Physics), straight belt tiles divide into **256 discrete integer positions** (`1/256` tile) per lane, with `64` positions per saturated item (`4` items/tile/lane). A basic belt advances `8` positions/tick (`8 / 256 * 60 = 1.875` tiles/sec, `7.5` items/sec/lane, `15` items/sec across both lanes), while turns use asymmetric discrete lengths (`106` inner-lane vs. `295` outer-lane positions) and splitters include a `51`-position internal alignment buffer (`128–179` input, `128` output). Integer positions eliminate floating-point drift across CPUs.
- **Relative-gap transport lines (`FFF #176`):** Instead of advancing absolute coordinates for every item on a belt each tick, [FFF #176](https://www.factorio.com/blog/post/fff-176) merges consecutive belts into contiguous transport lines storing **relative distances between adjacent items** plus two terminal gap integers (leading and trailing gaps). While items flow freely across 20–100 belt segments, each tick only increments/decrements those two terminal integers—turning an `O(N)` per-item traversal into `O(1)` work per uninterrupted transport line.
- **Deterministic multithreaded line groups (`FFF #364`):** Naive multithreading breaks lockstep determinism via race-dependent execution order. [FFF #364](https://factorio.com/blog/post/fff-364) partitions transport lines into **independent groups** whose lanes cannot interact (no cross-group side-loading or merging) within a tick. Each group updates in parallel on worker threads with zero inter-line synchronization, cutting belt update time on 10k-SPM belt megabases from `4 ms` to `1.6 ms` (`20%–40%` total update-time reduction) while remaining bit-for-bit deterministic.
- **Segment-based Fluids 2.0 (`FFF #416`, shipped in `2.0.7`):** Pre-2.0 fluids simulated per-pipe box propagation, making long pipelines slow and junction splits sensitive to entity build order. [FFF #416 (`Fluids 2.0`)](https://factorio.com/blog/post/fff-416) ([Wiki `Pipe`](https://wiki.factorio.com/pipe)) merges contiguous pipes and storage tanks into a single-fluid **segment** (modeled after the electric network): fluid no longer propagates tile-by-tile, junctions become build-order-independent, and machine pull rate scales proportionally to the segment's fill ratio.

## Desync Forensics & Heavy-Mode Verification

In lockstep multiplayer, any single-bit divergence between server and client triggers a desynchronization ([Official Factorio Wiki `Desynchronization`](https://wiki.factorio.com/Desynchronization); [Supercraft Desync Guide, Nov 2026](https://supercraft.host/wiki/factorio/desync_troubleshooting/)). Factorio treats desync debugging as a built-in engine subsystem rather than an ad-hoc log hunt:

1. **Automated Desync Report Bundles:** On desync, the client automatically captures a zip archive containing `desynced-level` (client state at divergence), `reference-level.zip` (server state on reconnect), `log`, `script.dat` (serialized mod `storage` tables), and `level_with_tags_tick_XXXX.dat` (tagged human-readable serialization of entities and state for diffing).
2. **Heavy Mode (`--heavy` / `/toggle-heavy-mode`):** Forces the engine to **save, reload, and compare the simulation state against itself every tick**. Because mod desyncs frequently stem from caching unserialized state outside persistent tables (or mutating state during `on_load`), heavy mode catches multiplayer non-compliance locally in singleplayer without needing a second peer.
3. **Explicit Consistency Probes:** `/c game.force_crc()` triggers an immediate state CRC check, and `/toggle-action-logging` records every local input action for deterministic replay reproduction.

## Three-Stage Modified Lua 5.2 Modding Lifecycle

Factorio embeds a **modified Lua 5.2** runtime enforcing a strict three-stage [Data Lifecycle](https://lua-api.factorio.com/latest/auxiliary/data-lifecycle.html) ([API `v2.1.28`](https://lua-api.factorio.com/latest/)):

| Stage | Scripts Executed (3 Rounds Each) | Shared State & Scope | Determinism Rule |
| :--- | :--- | :--- | :--- |
| **1. Settings** | `settings.lua` -> `settings-updates.lua` -> `settings-final-fixes.lua` | Startup-only; defines mod-setting prototypes (`mod-settings.dat`). | Discarded after stage; no prototype or runtime access. |
| **2. Prototype (`data`)** | `data.lua` -> `data-updates.lua` -> `data-final-fixes.lua` | Startup-only; builds immutable prototype templates (entities, recipes, items). | Shared Lua state is **completely discarded** after `data-final-fixes.lua`; extra/unknown fields are stripped so no startup globals leak into gameplay. |
| **3. Runtime (`control`)** | `control.lua` (event-driven callbacks) | Active gameplay; interacts with world via deterministic API objects. | Executed **single-threaded** in deterministic mod order (dependency graph, then alphabetical) so mod scripts cannot race across threads; persistent state must live in serialized `storage` (`script.dat`). |

## Comparison Against Lane 1 Lockstep & Rollback Engines

| Engine / System | Sync Model | Parallel Simulation | Scripting / Mod Sandbox | Desync Diagnostics |
| :--- | :--- | :--- | :--- | :--- |
| **Factorio `2.0`–`2.1`** | 60-UPS Lockstep (input stream) | Partitioned non-interacting transport-line groups (`FFF #364`) | 3-stage modified Lua 5.2 (single-threaded `control`) | Built-in `desynced-level` vs `reference-level.zip`, `--heavy` save/load self-check, `force_crc()` |
| **OpenRA** | Fixed-point Lockstep | Single-threaded sim | MiniYAML traits + Lua maps | Replay sync-hash verification |
| **OpenTTD `15`–`16`** | Lockstep | Single-threaded sim | NewGRF bytecode + Squirrel opcode-budgeted VM | Desync logs + replay verification |
| **OpenRCT2 `v0.5x`** | Lockstep | Single-threaded sim | `quickjs-ng` (no-JIT JS sandbox) | Network desync checks |
| **GGRS / WASM-4** | GGPO Rollback (save/restore snapshots) | Deterministic single-step frame advance | Pure Rust / 64 KB Wasm cartridge | Per-frame BLAKE3 state checksums + byte-diff harness |

## Design Trade-Offs, Failure Modes & Relevance to ROC Arcade (`#28437`)

- **Trade-offs & failure modes:** Lockstep eliminates bandwidth scaling bottlenecks for massive entity counts (10,000+ entities) at the cost of requiring every client to simulate the entire world and disallowing multithreaded mod execution. Factorio's `Fluids 2.0` segment abstraction traded away physical directional-flow simulation for `O(1)` segment math and build-order independence—a classic gameplay-vs-simulation trade-off. In `2.1` (maintenance/LTS era), Wube explicitly stopped adding new planets/mechanics to lock in modding API and multiplayer stability, illustrating the value of stabilizing a deterministic ABI once an ecosystem matures.
- **Concrete ROC Arcade (`#28437`) takeaways:**
  1. **Adopt Factorio's `--heavy` save/reload self-check pattern** inside the ROC Arcade deterministic test harness: serialize -> deserialize -> step -> BLAKE3-hash every N ticks in CI to catch hidden non-serialized state in Roc/Rust game cartridges before multiplayer testing.
  2. **Separate Prototype (`data`) vs. Runtime (`control`) stages** for ROC Arcade cartridge/mod manifests: discard startup/content-generation state before tick 0 so only validated, canonical prototype tables enter the deterministic simulation loop.
  3. **Use relative-gap arrays and graph-partitioned groups** for high-entity arcade genres (bullet-hell curtains, conveyor/automation puzzles, falling-sand/tower-defense waves) so Roc/Wasm cartridges stay well inside 60 Hz mobile/Android frame budgets without breaking determinism.

## Related Research Catalog Entries

- [GGRS & Wasm Deterministic Rollback Netcode (2025–2026): Safe Rust GGPO, State Checksums & Byte-Diff Desync Debugging](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)
- [OpenRA (2026): Playtests, .NET 10 ARM64, Fixed-Point Lockstep, MiniYAML Traits, Replays & GPLv3 Boundary](./openra-2026-playtests-dotnet10-arm64-fixed-point-lockstep-miniyaml-traits-replays-and-gplv3-boundary-for-roc-arcade-2026.md)
- [OpenRCT2 `v0.5.0`–`v0.5.8` (Dec 2026): `quickjs-ng` No-JIT Plugin Sandbox, Lockstep Desyncs, Android & OpenTTD `15`](./openrct2-v050-to-v058-dec-2026-quickjs-ng-no-jit-plugin-sandbox-lockstep-desyncs-android-and-openttd-15-for-roc-arcade-2026.md)
- [OpenTTD `15.0`–`16.0` (Dec 2026): NewGRF Bytecode Badges, Squirrel Opcode Sandbox, Lockstep Desync Replay & BaNaNaS](./openttd-150-to-160-dec-2026-newgrf-bytecode-badges-squirrel-opcode-sandbox-lockstep-desync-replay-and-bananas-for-roc-arcade-2026.md)
- [Lightyear `0.28`–`0.31`, Bevy `0.20` & Replicon: Deterministic Late-Join, Aeronet WebTransport & JSONL Desync Tracing vs. GGRS](./lightyear-028-to-031-bevy-020-replicon-deterministic-late-join-aeronet-webtransport-and-jsonl-desync-tracing-vs-ggrs-for-roc-arcade-2026.md)
- [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64 KB ROMs, `wasmi` Handhelds & Built-In Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
