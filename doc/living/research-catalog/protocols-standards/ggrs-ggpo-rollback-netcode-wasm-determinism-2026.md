---
slug: ggrs-ggpo-rollback-netcode-wasm-determinism-2026
title: "GGPO & GGRS (Rust) Rollback Netcode for Deterministic WebAssembly & Arcade Multiplayer"
category: protocols-standards
lane: games-and-engines
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - deterministic-fixed-point-physics-roc-rust.md
  - ../crosscutting/latency-ladder.md
---

# GGPO & `GGRS` (Rust) Rollback Netcode for Deterministic WebAssembly & Arcade Multiplayer

## Summary

Originated by **GGPO** (C++) for fighting games and brought into pure Rust and browser WebAssembly via **`GGRS`** (`gschup/ggrs`), **rollback netcode** eliminates perceived WAN input lag in action/arcade games by simulating local inputs immediately, predicting remote inputs, and—whenever a delayed remote input differs—restoring a saved frame snapshot and re-simulating forward within a single frame budget.

## Architecture & Evolution

- **Core Rollback Loop (`GGPO` -> `GGRS`)**:
  - Every tick (`60 Hz`), peers exchange compact fixed-size input bitmasks (plus optional checksums for desync detection) over UDP/WebRTC DataChannels.
  - Local inputs apply with `0`–`2` frames of optional input delay; missing remote inputs are predicted (typically repeating the previous frame's input).
  - When a true remote input arrives late and contradicts prediction, `GGRS` loads the last confirmed game-state snapshot, applies the corrected input, and fast-forwards `N` ticks cleanly before rendering the next frame.
- **Rust + WebAssembly Synergy (2025–2026)**:
  - `GGRS` pairs naturally with Rust ECS engines (Bevy) and **deterministic WebAssembly game hosts** (such as Nethercore's Wasm + GGRS architecture), because Wasm's isolated linear memory makes full-state snapshotting (`save`/`load`) and cross-platform determinism far easier to enforce than arbitrary native C++ heaps.

## Design Trade-Offs & Failure Modes

- **Strict Determinism Tax**: Any non-deterministic map iteration (`HashMap` with random `RandomState`), unseeded RNG, OS clock read, or cross-CPU floating-point divergence (`fma`, `sin`/`cos` libm differences) causes silent state desyncs—forcing **[fixed-point math or strict deterministic physics](deterministic-fixed-point-physics-roc-rust.md)** and `BTreeMap`/indexed arrays.
- **Snapshot & Re-Simulation CPU Budget**: A 7-frame rollback means running `save` every frame and up to 7 simulation ticks inside one 16.6ms frame; simulation state must stay tiny (kilobytes, not megabytes) and decoupled from audio/VFX rendering.
- **Player-Count Scaling**: Peer-to-peer full-mesh rollback shines for 2–4 player arcade/fighting/co-op games; large lobbies (16–64+ players) still require server-authoritative state sync with client-side prediction.

## Cross-Platform, Wasm & Android Implications

- Pure-Rust `GGRS` compiles cleanly to Linux, macOS, Windows, Android, and `wasm32` browsers (over WebRTC DataChannels or WebTransport datagrams), making cross-play between browser and native ROC Arcade clients straightforward.

## Concrete Relevance to `developing-today/code`

- **ROC Arcade Multiplayer (`#28437`)**: Roc's **pure functional `step : State, Inputs -> State`** signature is an _ideal_ natural fit for `GGRS`-style rollback netcode—state is already an explicit immutable value with zero hidden global mutable state, making frame snapshots, deterministic replays, and CI desync tests trivial.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: GGPO (`ggpo.net`) C++ origin, `gschup/ggrs` Rust rollback netcode with Bevy/browser Wasm P2P support, and deterministic Wasm + GGRS synchronization requirements are verified from primary repos and community documentation (2025–2026).

## Primary Citations

- [GitHub — `rollback-netcode` Rust/Wasm/Bevy/GGRS Ecosystem](https://github.com/topics/rollback-netcode)
- [GGPO & `gschup/ggrs` Rollback Netcode Community Discussion (Nov 11, 2025)](https://www.reddit.com/r/gamedev/comments/1ouhrhz/how_many_gamedevs_here_are_using_rollback_netcode/)
- [Nethercore — Deterministic WASM Games with GGRS Rollback Netcode](https://mcpmarket.com/es/tools/skills/nethercore-game-development)
