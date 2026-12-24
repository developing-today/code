---
slug: ggrs-matchbox-rust-webrtc-rollback-netcode-wasm-2026
title: "Deterministic Rollback Netcode in Rust & Wasm (2026): GGRS (bevy_ggrs 0.22), Matchbox WebRTC & OpenKumite"
category: games-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - ggrs-matchbox-cloudflare-signaling-roc-arcade.md
  - ../crosscutting/latency-ladder.md
---

# Deterministic Rollback Netcode in Rust & Wasm (2026): `GGRS` (`bevy_ggrs 0.22`), `Matchbox` WebRTC & `OpenKumite`

## Summary

For frame-tight 2-player and small-group arcade games running both natively and in browsers, the de facto Rust stack is **`GGRS`** (GGPO reimagined in Rust, with **`bevy_ggrs v0.22.0`**) layered over **`Matchbox`** (WebRTC full-mesh P2P DataChannels + lightweight signaling rooms). Production projects like **`OpenKumite`** prove this stack delivers zero-install browser + native (`wgpu` + `winit` + Wasm) 3D fighting-game rollback netplay.

## Architecture & Evolution

- **Rollback Simulation Loop (`GGRS`)**:
  - Predicts remote inputs locally so local controls feel instant (0–2 frames input delay), snapshots deterministic simulation state each tick, and rolls back + resimulates frames whenever a late remote packet contradicts prediction.
  - Exposes periodic state checksums so desyncs surface immediately during development and online matches.
- **Browser-Native P2P Transport (`Matchbox`)**:
  - Replaces raw UDP sockets (unavailable in browsers) with unordered, unreliable **WebRTC DataChannels** across both native and `wasm32` targets via a unified Rust socket trait, using a minimal WebSocket signaling server only to exchange SDP/ICE offers.
- **Reference Ecosystem Proof (`OpenKumite` & `orrery`)**:
  - `OpenKumite` runs a Rust 3D fighting game engine (`wgpu` + `winit` + `ggrs` + `webrtc` + `wasm`) identically natively and in the browser with local 2P and online rollback netplay; independent architecture reviews (`baadc0de/orrery`) highlight `ggrs`/`bevy_ggrs` + `matchbox` over `rust-libp2p` for fast-paced P2P game rooms.

## Design Trade-Offs & Failure Modes

- **Strict Cross-Architecture Determinism Burden**: Any platform-divergent floating-point transcendental (`sin`/`cos`), randomized `HashMap` iteration order, or leaked UI/audio state inside the simulation tick causes silent desyncs between native `x86_64`/`aarch64` and `wasm32` peers—use fixed-point math or strict IEEE-754 deterministic crates + sorted collections (`BTreeMap`).
- **Full-Mesh Scaling Ceiling**: `Matchbox`'s WebRTC full-mesh topology scales smoothly for 2–8 player arcade matches ($O(N^2)$ peer connections) but requires a relay/server-authoritative architecture for large lobbies; symmetric NATs still need TURN fallback.

## Cross-Platform, Wasm & Android Implications

- One Rust crate compiles identically to Linux/macOS/Windows/Android native and browser `wasm32` without separate netcode stacks.

## Concrete Relevance to `developing-today/code`

- **ROC Arcade Multiplayer (`#28437`)**: Pairing pure deterministic Roc simulation steps with a Rust `GGRS` + `Matchbox` host (backed by a **[Cloudflare Workers Durable Objects signaling room](ggrs-matchbox-cloudflare-signaling-roc-arcade.md)**) unlocks instant browser-to-browser multiplayer for every 2–4 player arcade cartridge.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `bevy_ggrs v0.22.0` (Bevy plugin for GGRS P2P rollback), `matchbox` WebRTC full-mesh P2P + signaling rooms, `OpenKumite` (`wgpu` + `winit` + `ggrs` + `webrtc` + WebAssembly native/browser 3D fighting rollback), and `orrery` ADR citing `ggrs`/`bevy_ggrs` + `matchbox` over `rust-libp2p` are verified from `lib.rs/game-development`, `github.com/openkumite/openkumite`, and `github.com/baadc0de/orrery`.

## Primary Citations

- [GitHub — `openkumite/openkumite`: Rust 3D Fighting Engine (`wgpu`, `GGRS`, WebRTC & Wasm Rollback)](https://github.com/openkumite/openkumite)
- [Lib.rs — Rust Game Development (`bevy_ggrs v0.22.0` & `matchbox`)](https://lib.rs/game-development)
- [GitHub — `baadc0de/orrery`: P2P Networking ADR (`ggrs` + `matchbox` vs. `rust-libp2p`)](https://github.com/baadc0de/orrery/blob/main/docs/references.md)
