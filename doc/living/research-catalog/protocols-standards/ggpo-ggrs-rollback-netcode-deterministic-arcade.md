# GGPO & GGRS Rollback Netcode for Deterministic Arcade & Fighting Games

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Overview

Traditional lockstep networking stalls local simulation whenever a remote peer's input packet arrives late, turning network jitter into sluggish controls. **GGPO** ("Good Game, Peace Out") pioneered **peer-to-peer rollback netcode** for arcade and fighting games: each peer predicts remote inputs (typically repeating the last confirmed button state), advances immediately for zero-feel local responsiveness, and silently rolls back to a saved snapshot and re-simulates multiple frames inside a single render tick whenever a misprediction is corrected. **GGRS** reimagines GGPO in safe Rust with a data-driven request loop and first-class WebAssembly/WebRTC browser support.

## Verified Architecture & Evolution

### 1. GGPO (C++ Reference SDK)

- **Model & License**: Open-sourced under the **MIT License** ([pond3r/ggpo](https://github.com/pond3r/ggpo)), GGPO coordinates 2–4 player P2P UDP sessions (demonstrated by its `vectorwar` sample) via C-style host callbacks for saving state, loading state, advancing a frame, and logging desync checksums.
- **Platform Constraint**: The upstream reference repository targets Windows (Visual Studio 2019 + CMake), motivating cross-platform rewrites for Linux, macOS, Android, and WebAssembly ([pond3r/ggpo](https://github.com/pond3r/ggpo)).

### 2. GGRS (Rust Rollback Reimagination)

- **Request-Driven Loop vs. Callbacks**: Instead of registering mutable callbacks (which clash with Rust's ownership rules and ECS schedulers), [gschup/ggrs](https://github.com/gschup/ggrs) returns an ordered list of explicit requests (`SaveGameState`, `LoadGameState`, `AdvanceFrame`) each tick for the host engine to execute.
- **Session Modes**: Supports live **P2P sessions**, **Spectator sessions**, and **SyncTest sessions** (which intentionally force rollbacks every frame locally and compare state checksums to catch nondeterminism bugs during CI/dev before shipping).
- **Browser / Wasm32 Netplay via Matchbox**: GGRS integrates with **Matchbox** WebRTC data-channel sockets via a feature flag, enabling P2P rollback multiplayer directly inside web browsers (demonstrated with Bevy and Macroquad demos) ([gschup/ggrs](https://github.com/gschup/ggrs)).
- **Ecosystem Siblings**: `backroll-rs` (`HouraiTeahouse/backroll-rs`) provides an async pure-Rust GGPO alternative, while `bevy_ggrs` bridges GGRS into Bevy's ECS ([Bevy ECS Fixed-Timestep & Wasm (Starter Draft)](../software-tools/bevy-ecs-deterministic-fixed-timestep-wasm.md)).

## Determinism Requirements & Failure Modes

| Requirement                  | Failure Mode if Violated                                                                                                                         | Mitigation Pattern                                                                                                                                                                                                                                |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Bit-Identical Simulation** | Divergent floating-point rounding (`f32`/`f64` across x86 vs. ARM vs. Wasm), `HashMap` iteration order, or unseeded RNG causes permanent desync. | Use fixed-point integer math (or deterministic IEEE-754 without FMA/fast-math), `BTreeMap`/dense arrays, explicit PRNG state in snapshot, and GGRS `SyncTest` in CI ([Testing Doctrine: PBT & MBT](../crosscutting/testing-doctrine-pbt-mbt.md)). |
| **Fast Snapshot Save/Load**  | Heap-heavy state cloning blows the 16.67 ms (60 Hz) budget when rolling back 4–8 frames.                                                         | Keep simulation state in flat POD structs or a fixed 64 KB linear buffer (as in [WASM-4](../software-tools/wasm4-tic80-fantasy-console-architectures.md)), separate from audio/VFX presentation state.                                            |
| **Input Delay Tuning**       | 0-frame delay maximizes rollback visual snaps on high-RTT links; excessive delay feels sluggish.                                                 | Combine 1–2 frames of local input delay with a bounded rollback window (e.g., 6–8 frames) and time-sync frame-advantage throttling.                                                                                                               |

## Relevance to ROC Arcade Catalog (`#28437`) & `id`

- **Pure Functional Simulation Advantage**: [Roc](../software-tools/roc.md) game loops are pure value transformations (`State, Inputs -> State`), making snapshot storage, deterministic rollback, and [Deterministic Replay Overlays](../topics-concepts/deterministic-replay-overlays.md) / [zkVM Lockstep Replay Formats](../topics-concepts/zkvm-lockstep-replay-formats.md) structurally natural without hidden mutable globals.
- **Browser & Mobile Transport**: Pairing GGRS-style rollback with [WebTransport & WebRTC](../protocols-standards/webtransport-webrtc.md) ([WebRTC DataChannel & Matchbox (Starter Draft)](../protocols-standards/webrtc-datachannel-ggrs-matchbox-browser-netplay.md)) lets ROC Arcade titles run P2P multiplayer across desktop, Android, and browser clients with minimal signaling infrastructure on Cloudflare Workers.

## Related Catalog Entries

- [WebRTC DataChannel & Matchbox Browser Netplay (Starter Draft)](../protocols-standards/webrtc-datachannel-ggrs-matchbox-browser-netplay.md)
- [Bevy ECS Deterministic Fixed-Timestep & Wasm (Starter Draft)](../software-tools/bevy-ecs-deterministic-fixed-timestep-wasm.md)
- [WebTransport & WebRTC](../protocols-standards/webtransport-webrtc.md)
- [Deterministic Replay Overlays](../topics-concepts/deterministic-replay-overlays.md)
- [ID Leaderboard v1](../protocols-standards/id-leaderboard-v1.md)

## Sources

- [pond3r/ggpo — Good Game, Peace Out Rollback Network SDK (GitHub)](https://github.com/pond3r/ggpo)
- [gschup/ggrs — P2P Rollback Networking in Rust (GitHub)](https://github.com/gschup/ggrs)
- [GitHub Topics: rollback-netcode](https://github.com/topics/rollback-netcode)
