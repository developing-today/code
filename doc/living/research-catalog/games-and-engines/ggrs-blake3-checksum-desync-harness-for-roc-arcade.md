---
slug: ggrs-blake3-checksum-desync-harness-for-roc-arcade
title: "Designing a GGRS + BLAKE3 MatchState Checksum Desync Harness for ROC Arcade (#28437)"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md
  - ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md
---

# Designing a `GGRS` + `BLAKE3` `MatchState` Checksum Desync Harness for `ROC Arcade` (`#28437`)

## Executive Summary

In rollback netcode, a single 1-bit divergence (an uninitialized padding byte, a `HashMap` iteration order, or an ARM64 FMA instruction) silently splits two players into completely different games within seconds. **`GGRS`** (`gschup/ggrs`, 100% safe-Rust GGPO) turns determinism verification into an automated CI gate via **`SyncTestSession`**: on every tick, `SyncTestSession` intentionally rolls back `check_distance` frames (`4`–`8`), re-simulates forward, and compares the newly computed state checksum against the original frame's checksum (`SessionBuilder::with_check_distance`).

Pairing `GGRS` with **canonical `postcard` serialization + `BLAKE3` 128-bit/64-bit checksums** and **first-differing-byte state dumps** gives the 298-game **ROC Arcade Program (`#28437`)** a zero-network, deterministic CI desync harness that catches bugs before merge—while separating simulation ticks from presentation/audio so rollback frames never stutter or double-trigger SFX.

## Architecture & State Model

### 1. Request-Driven Rollback Loop (`GgrsRequest`)

Unlike C `GGPO`'s unsafe function-pointer callbacks, `GGRS` returns a `Vec<GgrsRequest<T>>` on every `advance_frame()` call, giving the ROC Arcade host explicit control over memory, serialization, and audio:

- **`GgrsRequest::SaveGameState { cell, frame }`**: Serialize the pure Roc `MatchState` (plus any host physics state such as `rapier2d` sets) into a canonical flat byte buffer (`postcard`), compute `blake3::hash(&bytes)` (truncating to `u128` for `GGRS`'s checksum field), and call `cell.save(frame, Some(snapshot), Some(checksum))`.
- **`GgrsRequest::LoadGameState { cell, frame }`**: Restore `MatchState` from `cell.load()`, **without** mutating presentation-only state (camera smoothing, particle pools, audio mixer clock).
- **`GgrsRequest::AdvanceFrame { inputs }`**: Execute exactly one fixed-timestep (`60 Hz`) pure simulation tick with the confirmed/predicted inputs.

### 2. CI Gate: `SyncTestSession` with Forced Rollback (`check_distance = 4..8`)

Per `docs.rs/ggrs` (`SessionBuilder`), `SyncTestSession` simulates a rollback **every single frame** across the last `check_distance` frames and asserts checksum equality:

1. **Per-Cartridge PR Gate**: Run a 3,600-frame (60-second) scripted + seeded-random input trace through `SyncTestSession` with `check_distance = 8` on Linux x86_64. Any non-deterministic RNG, un-snapshotted timer, or floating-point drift fails CI immediately with `GgrsError::MismatchedChecksum`.
2. **Cross-Architecture Parity Gate**: Execute the identical input trace on Linux x86_64, Android ARM64, and `wasm32-unknown-unknown` (headless `wasmtime` / browser runner) and compare the final and per-60-frame `BLAKE3` digests.
3. **First-Differing-Byte Desync Forensics**: On any `MismatchedChecksum` (in CI) or `GgrsEvent::DesyncDetected` (in live `P2PSession` over `Iroh`/WebRTC), dump both canonical serialized `MatchState` payloads and report the **exact byte offset and decoded struct field** of the first divergence.

### 3. Audio Suppression & Rollback-Safe Presentation

Re-simulating 4–8 frames inside a single 16.67 ms display tick causes hideous doubled audio if sound effects fire directly inside `AdvanceFrame`:

- **Event-Log + Confirmed-Frame Audio**: Have the pure simulation emit tagged `SfxEvent { frame, sound_id, entity_id }` into a ring buffer instead of calling the audio backend directly.
- **Suppress During Rollback / Cross-Fade**: Track `in_rollback` (set true on `LoadGameState` until `current_frame > max_confirmed_frame` or the final display tick). Suppress one-shot SFX triggers during re-simulated frames, and only trigger or cross-fade audio once per logical `(frame, entity_id, sound_id)` key (retiring speculative sounds smoothly if a rollback cancels the hit).

## Harness Design Matrix

| Component           | Implementation Choice                                         | Target Budget / Setting                                              | Failure Mode Prevented                                                   |
| :------------------ | :------------------------------------------------------------ | :------------------------------------------------------------------- | :----------------------------------------------------------------------- |
| Session Mode (CI)   | `GGRS` `SyncTestSession` (`SessionBuilder`)                   | `check_distance = 8`, 3,600 ticks (`60 Hz`)                          | Un-snapshotted state, leaky global timers, broken `LoadGameState`        |
| Live Netplay Desync | `GGRS` `P2PSession` (`DesyncDetection::On { interval: 10 }`)  | Checksum exchange every 10 frames (`~167 ms`) over `Iroh` / WebRTC   | Silent live-match divergence between desktop, Android, and browser peers |
| Snapshot Encoding   | Canonical `postcard` (flat struct, no `HashMap` / no padding) | `< 64 KiB` per frame (mirroring `WASM-4` RAM discipline)             | Heap churn, GC pauses, and >2 ms/frame rollback spikes                   |
| State Hashing       | `BLAKE3` (`blake3::hash(&bytes)` → `u128`)                    | `< 50 µs` for 64 KiB state on x86_64/ARM64/`wasm32`                  | Slow SHA-256 hashing eating into 8-frame re-simulation budget            |
| Audio Handling      | Frame-keyed `SfxEvent` ring buffer + rollback suppression     | Suppress during `LoadGameState` catch-up; short cross-fade on cancel | Machine-gun doubled SFX during 4–8 frame rollbacks                       |

## Failure Modes & Cross-Platform / Wasm / Android Implications

1. **Padding Bytes & `HashMap` Entropy**: Hashing raw `#[repr(C)]` memory directly leaks uninitialized struct padding bytes into `BLAKE3`, causing false desyncs. Always hash canonical serialized bytes (`postcard`) and ban `std::collections::HashMap` inside `MatchState` (use `BTreeMap` or dense `Vec`/slot arrays).
2. **Cross-ISA Float Divergence**: `wasm32` has deterministic IEEE-754 semantics (except NaN payloads, which must be canonicalized), whereas native ARM64 vs x86_64 can diverge on hardware FMA or `libm` transcendentals. Either use fixed-point integers in pure Roc game logic or enforce software `libm` + disabled FMA contraction.
3. **Wasm + Android Cross-Play**: `GGRS` compiles cleanly to `wasm32-unknown-unknown`, Linux, macOS, Windows, and Android, letting a single `ROC Arcade` cartridge run identical `SyncTestSession` determinism checks across all three platforms.

## Verified Facts vs Vendor Claims vs Speculation

- **Verified Facts**:
  - `GGRS` (`github.com/gschup/ggrs`) is a 100% safe-Rust reimagination of `GGPO` using a request-driven loop (`GgrsRequest::SaveGameState`, `LoadGameState`, `AdvanceFrame`).
  - `docs.rs/ggrs` confirms `SyncTestSession` simulates a rollback every frame, re-simulates the last `check_distance` frames, and compares state checksums against the originals; `P2PSession` supports `DesyncDetection` and `GgrsEvent`.
  - Practitioner reports confirm serialized `MatchState` hashing + first-differing-byte dumps pinpoint desync fields directly.
- **Vendor / Community Claims**:
  - Community `GGRS`/`GGPO` guides cite 6–8 frames (`~100–133 ms`) as the practical upper rollback budget for responsive `60 Hz` arcade/fighting games.
- **Speculation & Open Integration**:
  - Exact per-frame `postcard` + `BLAKE3` latency across the first reference `ROC Arcade` cartridges (`#28437`) will be measured once the shared `SyncTestSession` CI runner lands in `developing-today/code`.

## Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`Roc` & `ROC Arcade` (`#28437`)**: Pure-functional `Roc` `Model -> Input -> Model` transitions map 1:1 onto `GGRS`'s `AdvanceFrame` contract—making `SyncTestSession` (`check_distance = 8`) a mandatory, low-friction PR gate across all 298 arcade cartridges.
- **`id`**: `Iroh` QUIC datagrams (and WebRTC fallback for browsers) serve as the `NonBlockingSocket` transport beneath `GGRS` `P2PSession`, giving `id` peers instant P2P arcade sessions with live `BLAKE3` desync telemetry.
- **`Launchpad`, `Super` & `Fleet`**: Headless `SyncTestSession` suites run cheaply on `Launchpad` and `Fleet` CI runners without GPUs, while `Super` can host lightweight replay/spectator relays (`SpectatorSession`).

## Primary Citations

- [GitHub — `gschup/ggrs`: 100% Safe Rust `GGPO` P2P Rollback Netcode SDK](https://github.com/gschup/ggrs)
- [Docs.rs — `ggrs::SessionBuilder` (`SyncTestSession` & `check_distance`)](https://docs.rs/ggrs/latest/ggrs/struct.SessionBuilder.html)
- [Docs.rs — `ggrs` Crate Root & `P2PSession` API](https://docs.rs/ggrs)
- [MultiplayerGameDevs — Deterministic Wasm Rollback & Serialized `MatchState` Byte-Diff Desync Detection (Nov 28, 2025)](https://www.reddit.com/r/MultiplayerGameDevs/comments/1p97kqx/multiplayer_game_devs_how_much_are_you_doing_to/)
- [Companion Catalog Article — `GGRS` & Wasm Deterministic Rollback Netcode](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)
- [Companion Catalog Article — `GGPO` Rollback Determinism, Snapshot & Audio Costs](./ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md)
