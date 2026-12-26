---
slug: deterministic-rollback-netcode-wasm-arcade
title: "Deterministic Rollback Netcode (GGPO/GGRS) in Wasm Arcade Engines"
category: topics-concepts
lane: games-and-engines
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - deterministic-replay-overlays.md
  - ../protocols-standards/id-run-v1.md
  - ../protocols-standards/webtransport-webrtc.md
  - ../software-tools/godot-46-to-48-libgodot-jolt-web-export.md
  - ../software-tools/raylib-60-c99-arcade-host-wasm-roc.md
---

# Deterministic Rollback Netcode (GGPO/GGRS) in Wasm Arcade Engines

## 1. Executive Summary

**Rollback netcode**—pioneered by **GGPO** and reimagined in safe Rust by **GGRS** (`gschup/ggrs`, MIT/Apache-2.0) and **`bevy_ggrs`** (`v0.22.0`)—eliminates local input lag in fast-paced arcade and fighting games by predicting remote inputs, advancing local simulation immediately, and—whenever a late remote packet contradicts a prediction—restoring a saved state snapshot and resimulating forward to the current frame within a single render tick ([GGRS GitHub](https://github.com/gschup/ggrs), [bevy_ggrs on crates.io](https://crates.io/crates/bevy_ggrs), [Rollback Netcode Explained](https://crux.supercraft.host/blog/rollback-netcode-explained/)).

In browser/WebAssembly arcade engines (such as the 298-game **ROC Arcade Catalog**, `#28437`), rollback netcode shares the exact same core invariant as verifiable replays in [ID Run v1](../protocols-standards/id-run-v1.md) and [Deterministic Replay Overlays](deterministic-replay-overlays.md): **bit-exact cross-platform simulation** paired with fast, allocation-free state snapshots. Achieving that invariant across Chrome/V8, Firefox/SpiderMonkey, Safari/JavaScriptCore, and native ARM64/x86_64 requires banning **Wasm 3.0 Relaxed SIMD**, avoiding non-canonical floating-point `NaN` bit patterns (or using fixed-point/integer physics), and bounding snapshot memory to a flat linear arena.

## 2. Architecture, Request Loop & State Model

### 2.1 GGRS Request-Driven Architecture (vs. GGPO Callbacks)

Unlike classic C++ GGPO (which registers function-pointer callbacks), **GGRS** returns an ordered list of explicit requests each tick (`SaveGameState`, `LoadGameState`, `AdvanceFrame`) that the host loop fulfills ([GGRS GitHub](https://github.com/gschup/ggrs)). In ECS engines (`bevy_ggrs v0.22.0`), this maps cleanly to two dedicated schedules ([bevy_ggrs on crates.io](https://crates.io/crates/bevy_ggrs), [Extreme Bevy](https://johanhelsing.studio/posts/extreme-bevy)):

1. **`ReadInputs`**: Samples local keyboard/gamepad bitmasks once per frame.
2. **`GgrsSchedule`**: Executes deterministic simulation systems `0..N` times per render frame (once normally, or `k + 1` times during a `k`-frame rollback). Only explicitly registered components/resources (`rollback_component_with_clone::<T>()`) are snapshotted; pure presentation state (camera shake, particles, audio triggers) stays outside the rollback boundary.
3. **`Session::SyncTest`**: Built-in deterministic verification harness that forces artificial rollbacks every frame and compares state checksums—catching hidden non-determinism (e.g., `HashMap` iteration order or unseeded RNG) in CI before shipping P2P multiplayer ([bevy_ggrs on crates.io](https://crates.io/crates/bevy_ggrs)).

### 2.2 Wasm & Cross-CPU Determinism Hazards (Wasm 2.0 / 3.0)

WebAssembly is _mostly_ deterministic, but the Wasm specification and **Wasm 3.0** (completed Sep 17, 2025) contain four explicit sources of cross-engine non-determinism documented in the Wasmtime differential-fuzzing guide and the Relaxed SIMD spec ([Wasm 3.0 Announcement](https://webassembly.org/news/2025-09-17-wasm-3.0/), [Relaxed SIMD Proposal](https://github.com/WebAssembly/relaxed-simd/blob/main/proposals/relaxed-simd/Overview.md), [Wasmtime Fuzzing Docs](https://docs.wasmtime.dev/contributing-fuzzing.html)):

| Hazard                                | Root Cause in Wasm Spec                                                                                                                                                                            | Mitigation for Arcade Rollback                                                                                                                                  |
| :------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Wasm 3.0 Relaxed SIMD**             | Instructions like `relaxed f32x4.madd`/`nmadd` (1 vs. 2 roundings), `relaxed_i8x16_swizzle`, `relaxed i32x4.trunc_*`, `f32x4.min`/`max`, and `q15mulr` explicitly allow hardware-dependent results | **Ban Relaxed SIMD** in simulation crates (`-C target-feature=-relaxed-simd`); permit only fixed-width Wasm SIMD or scalar integer ops                          |
| **Floating-Point `NaN` Bit Patterns** | IEEE-754 ops producing `NaN` may yield different quiet/payload bit patterns across engines, corrupting state-hash checksums                                                                        | Use **fixed-point (`I32F32`/integer)** simulation math for physics/gameplay; if floats are unavoidable, forbid `NaN` generation and canonicalize before hashing |
| **Transcendentals & `HashMap` Order** | `libm`/JS `sin`/`cos`/`atan2` rounding differs across runtimes; Rust `HashMap` uses randomized SipHash seeds                                                                                       | Use deterministic integer/lookup-table trig (`libm` pure-Rust or fixed-point CORDIC) and `BTreeMap` / dense slot-map arrays                                     |
| **Stack & `memory.grow` Limits**      | Call-stack depth and `memory.grow` failure thresholds vary across browsers and native engines                                                                                                      | Avoid deep recursion; pre-allocate a fixed-maximum Wasm linear memory arena at startup                                                                          |

## 3. Transport Layer: WebRTC DataChannels (`Matchbox`) vs. WebTransport

Because browsers cannot open raw UDP sockets, Wasm rollback games replace GGRS's native UDP socket with an unreliable, unordered browser transport ([Extreme Bevy](https://johanhelsing.studio/posts/extreme-bevy), [WebTransport & WebRTC](../protocols-standards/webtransport-webrtc.md)):

- **WebRTC DataChannels (`matchbox_socket` / `bevy_matchbox`)**: Direct browser-to-browser P2P over ICE/STUN/TURN with a lightweight WebSocket signaling server (`matchbox_server`). Enable the `ggrs` feature on `bevy_matchbox` and the **`wasm-bindgen` feature on `bevy_ggrs`** (without `wasm-bindgen`, Wasm timers fail to drive GGRS keepalives and sessions disconnect) ([Extreme Bevy](https://johanhelsing.studio/posts/extreme-bevy)).
- **WebTransport (HTTP/3 QUIC Datagrams)**: Ideal for client-to-server authoritative or relay-assisted browser sessions (no ICE/SDP signaling ceremony), though it requires a TLS-terminated HTTP/3 server rather than direct browser-to-browser P2P.
- **Packet Pacing, Input Redundancy & Desync Detection**: Send the last `N` frames of compressed input bitmasks (1–2 bytes/tick) in every datagram so single-packet loss rarely triggers a rollback; exchange periodic rolling state checksums (e.g., BLAKE3 or FNV-1a over the canonical simulation arena) so desyncs surface immediately rather than silently diverging.

## 4. Snapshot Memory Budget & Performance Engineering

For a 60 Hz arcade game with an **8-frame rollback window** (covering up to ~133 ms one-way / ~266 ms RTT jitter), the simulator must save a snapshot every frame and potentially load + resimulate up to 8 ticks inside a single 16.6 ms budget:

- **Flat POD Arena Layout**: Pack all authoritative simulation state (entities, projectiles, timers, PRNG state, score) into a single contiguous `#[repr(C)]` struct or fixed-capacity SoA arena (`<= 64 KiB` for typical 2D arcade games). A ring buffer of 12 snapshots consumes `< 768 KiB` total RAM and copies via a single linear `memcpy` with zero heap allocations.
- **Copy-on-Write / Sparse Dirty Bitmaps**: For larger tilemaps or destructible arenas, keep static level geometry immutable outside the snapshot and store only a compact dirty-tile delta log inside the rollback ring.
- **Separating Sim from Render**: Never run rendering, DOM/Canvas updates, or audio playback inside `GgrsSchedule`; emit one-shot visual/audio events only for newly confirmed frames or with rollback-aware deduplication (`(frame_id, event_id)`).

## 5. Evidence Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**: GGRS request-list API, MIT/Apache-2.0 licensing, `bevy_ggrs v0.22.0` (`ReadInputs`, `GgrsSchedule`, `Session::SyncTest`, `wasm-bindgen` feature requirement), `matchbox` WebRTC DataChannel integration ([GGRS GitHub](https://github.com/gschup/ggrs), [bevy_ggrs on crates.io](https://crates.io/crates/bevy_ggrs), [Extreme Bevy](https://johanhelsing.studio/posts/extreme-bevy)); Wasm 3.0 completion (Sep 17, 2025) and explicit non-determinism of Relaxed SIMD (`madd`, `swizzle`, `min`/`max`, `q15mulr`), NaN bit patterns, stack exhaustion, and `memory.grow` ([Wasm 3.0 Announcement](https://webassembly.org/news/2025-09-17-wasm-3.0/), [Relaxed SIMD Proposal](https://github.com/WebAssembly/relaxed-simd/blob/main/proposals/relaxed-simd/Overview.md), [Wasmtime Fuzzing Docs](https://docs.wasmtime.dev/contributing-fuzzing.html)).
- **Project / Community Claims**: Rollback netcode guides and GGRS demos assert that input-only synchronization achieves ultra-low bandwidth and near-local feel across typical broadband latencies while keeping game logic written as simple forward-only systems ([Extreme Bevy](https://johanhelsing.studio/posts/extreme-bevy), [Rollback Netcode Explained](https://crux.supercraft.host/blog/rollback-netcode-explained/)).
- **Speculation / Unmeasured Lab Targets**: Keeping per-frame Wasm snapshot save/load strictly under `< 0.1 ms` for all 298 ROC Arcade Catalog games—and exact fixed-point (`I32F32`) vs. scalar `f32` CPU overhead in compiled Roc-to-Wasm modules—remains a design target to benchmark per game archetype once the Roc Wasm host harness runs in CI.

## 6. Cross-Platform, Wasm & Android Implications

- **Browser / Wasm**: Compile simulation cores with `-C target-feature=-relaxed-simd`, ship `wasm-bindgen` timers for GGRS, and pair with `matchbox` WebRTC DataChannels (or WebTransport relay) for zero-install browser multiplayer.
- **Android**: Native Rust/Android builds (`aarch64-linux-android`) can share the exact same fixed-point simulation crate and play cross-platform against browser Wasm clients over WebRTC/Iroh as long as both sides enforce identical fixed-point math and build-version hashes.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super, and `Fleet`

- **Roc (ROC Arcade Catalog `#28437`)**: Roc's pure-functional value semantics (`Model -> Input -> Model`) map _directly_ onto rollback snapshots—every tick's `Model` is already an explicit value with zero hidden global state, making fixed-point Roc arcade cores ideal for both GGRS rollback and [Deterministic Replay Overlays](deterministic-replay-overlays.md).
- **`id` (`ID Run v1`)**: Because rollback netcode enforces deterministic `(version_hash, seed, input_stream[])` execution, every multiplayer match automatically yields a compact, cryptographically verifiable [ID Run v1](../protocols-standards/id-run-v1.md) replay envelope (`< 5 KB` for 5 minutes at 60 Hz) that can be audited offline or rendered as rival ghost overlays.
- **`Launchpad` & `Super`**: Can host lightweight WebRTC signaling (`matchbox_server`) or WebTransport matchmaking rooms on Cloudflare Durable Objects / `Super` edge nodes so two `Launchpad` browser players connect in one click.
- **`Fleet`**: Bare-metal `Fleet` CI runners can execute headless `Session::SyncTest` and cross-engine Wasmtime vs. native determinism checks on every arcade game PR before publishing to the catalog.

## 8. Primary Citations

1. [GGRS — P2P Rollback Networking in Rust (`gschup/ggrs`)](https://github.com/gschup/ggrs)
2. [`bevy_ggrs` v0.22.0 — crates.io](https://crates.io/crates/bevy_ggrs)
3. [Extreme Bevy: Making a P2P Web Game with Rust, `bevy_ggrs`, and Matchbox — Johan Helsing](https://johanhelsing.studio/posts/extreme-bevy)
4. [Wasm 3.0 Completed — WebAssembly.org (Sep 17, 2025)](https://webassembly.org/news/2025-09-17-wasm-3.0/)
5. [WebAssembly Relaxed SIMD Proposal Overview](https://github.com/WebAssembly/relaxed-simd/blob/main/proposals/relaxed-simd/Overview.md)
6. [Wasmtime Fuzzing Documentation — Sources of WebAssembly Non-Determinism](https://docs.wasmtime.dev/contributing-fuzzing.html)
7. [Rollback Netcode: How It Works and When to Use It](https://crux.supercraft.host/blog/rollback-netcode-explained/)
