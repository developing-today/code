---
slug: ggrs-and-matchbox-deterministic-rollback-netcode-over-webrtc-for-rust-and-wasm-2026
title: "GGRS + Matchbox (bevy_ggrs v0.22): Deterministic Rollback Netcode Over WebRTC Full-Mesh for Native & Browser WebAssembly"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - roc-arcade-ggrs-matchbox-webrtc-rollback-netplay-spec.md
  - bevy-016-to-018-ecs-relationships-immutable-components-gpu-driven-rendering-and-webgpu-2026.md
---

# `GGRS` + `Matchbox` (`bevy_ggrs` `v0.22`): Deterministic Rollback Netcode Over WebRTC Full-Mesh for Native & Browser WebAssembly

## Summary

For latency-sensitive 2-to-4 player arcade and fighting games in Rust and WebAssembly, **`GGRS`** (a Rust reimplementation of `GGPO` deterministic rollback netcode, integrated with Bevy via **`bevy_ggrs v0.22`**) paired with **`Matchbox`** (WebRTC full-mesh P2P DataChannels + lightweight signaling server) is the battle-tested 2026 stack—enabling identical rollback netplay across native (`wgpu` + `winit`) and browser WebAssembly builds, as demonstrated in production 3D fighting engines like **`OpenKumite`**.

## Architecture & Evolution

- **Deterministic Simulation + Snapshot Rollback (`GGRS`)**:
  - Rather than waiting for remote inputs every frame (lockstep delay), each peer predicts remote inputs locally, advances simulation immediately, and snapshots deterministic game state per frame.
  - When actual remote inputs arrive and diverge from prediction, `GGRS` restores the last confirmed snapshot and fast-forwards simulation to the current frame in a single render tick—masking network jitter with zero perceived local input lag.
- **Browser-Compatible P2P Transport (`Matchbox`)**:
  - Browsers cannot open raw UDP sockets; **`Matchbox`** bridges this gap using **WebRTC unreliable DataChannels** in a full-mesh topology bootstrapped by a minimal signaling room server, presenting the exact same socket abstraction on native desktop and `wasm32` browser builds.

## Design Trade-Offs & Failure Modes

- **Strict Cross-Platform Determinism Required**: Any nondeterministic floating-point behavior (`sin`/`cos` libm differences, HashMap iteration order, unseeded RNG) causes **desyncs** between native and Wasm peers! Pure-functional **Roc** game state with fixed-point or integer-tick logic + immutable value snapshots is _uniquely_ well-suited to rollback determinism.
- **Full-Mesh Scaling Ceiling**: WebRTC full-mesh bandwidth grows as $O(N^2)$—ideal for 2–4 player arcade/fighting games, unsuitable for 32+ player arenas (which need authoritative server/client replication).

## Cross-Platform, Wasm & Android Implications

- Runs identically on Linux/macOS/Windows native binaries, browser `wasm32` (`OpenKumite` proves `wgpu` + `winit` + `GGRS` + `WebRTC` in-browser), and Android WebView/native hosts.

## Concrete Relevance to `developing-today/code`

- **ROC Arcade (`#28437`) 2-Player Online Netplay**: Specify **[a `GGRS` + `Matchbox` WebRTC rollback netplay harness for pure-Roc arcade cartridges](roc-arcade-ggrs-matchbox-webrtc-rollback-netplay-spec.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `bevy_ggrs v0.22.0`, `matchbox` WebRTC full-mesh P2P + signaling rooms, and `OpenKumite` (`wgpu` + `winit` + `GGRS` + `WebRTC` + `WebAssembly` native/browser rollback fighting engine) are verified from `lib.rs/game-development`, `github.com/openkumite/openkumite`, and `github.com/baadc0de/orrery/blob/main/docs/references.md`.

## Primary Citations

- [Lib.rs — Rust Game Development Crates (`bevy_ggrs v0.22.0` & `matchbox`)](https://lib.rs/game-development)
- [GitHub — `openkumite/openkumite` (Rust + `wgpu` + `GGRS` + `WebRTC` + WebAssembly Rollback Fighting Engine)](https://github.com/openkumite/openkumite)
- [GitHub — `baadc0de/orrery` Architecture References (`ggrs`/`bevy_ggrs` & `matchbox` WebRTC Full-Mesh)](https://github.com/baadc0de/orrery/blob/main/docs/references.md)
