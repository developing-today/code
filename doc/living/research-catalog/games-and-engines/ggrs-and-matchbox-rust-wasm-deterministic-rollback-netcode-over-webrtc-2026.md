---
slug: ggrs-and-matchbox-rust-wasm-deterministic-rollback-netcode-over-webrtc-2026
title: "GGRS + Matchbox: Pure-Rust & WebAssembly Deterministic Rollback Netcode over WebRTC DataChannels"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - ggrs-matchbox-webrtc-rollback-netplay-for-roc-arcade.md
  - wasm4-64kb-webassembly-fantasy-console-mmio-save-states-and-ggpo-netplay-2026.md
---

# `GGRS` + `Matchbox`: Pure-Rust & WebAssembly Deterministic Rollback Netcode over `WebRTC` DataChannels

## Summary

Pairing **`GGRS`** (a pure-Rust GGPO reimplementation, commonly integrated via `bevy_ggrs`) with **`Matchbox`** (`matchbox_server` signaling + `matchbox_socket` unreliable `WebRTC` DataChannels) delivers **low-bandwidth, peer-to-peer rollback netcode** that runs identically in **WebAssembly browsers and native desktop/mobile builds**—transmitting only compact per-frame player inputs and re-simulating deterministically when remote inputs arrive late.

## Architecture & Evolution

- **Why `Matchbox` Is Needed Alongside `GGRS`**:
  - `GGRS` supports raw UDP natively, but web browsers forbid raw UDP sockets.
  - `Matchbox` bridges the gap using a lightweight signaling server (`matchbox_server`, scoped by room URLs like `game_id?next=2`) to establish direct P2P **unreliable `WebRTC` DataChannels** (`bevy_matchbox` with `features = ["ggrs"]`).
- **Deterministic Rollback Execution Loop**:
  - Local input sampling (`ReadInputs`) is separated from gameplay simulation (`GgrsSchedule`).
  - On every render frame, `GgrsSchedule` may execute **0, 1, or multiple times** to roll back to the last confirmed snapshot and fast-forward with newly arrived remote inputs.
  - Only inputs cross the wire—keeping bandwidth tiny and letting gameplay code remain clean forward-simulation logic.

## Design Trade-Offs & Failure Modes

- **Strict Determinism Requirement**: Any non-deterministic iteration order (`HashMap` with random `RandomState`), unseeded RNG, or cross-platform floating-point divergence causes silent **desyncs** unless checksummed and caught with desync detection.
- **Wasm Footgun (`wasm-bindgen`)**: Failing to enable `features = ["wasm-bindgen"]` on `bevy_ggrs` causes browser WebRTC connections to drop silently after a short interval.
- **NAT / Symmetric Firewall Fallback**: Direct WebRTC P2P requires STUN/TURN fallback for restrictive NATs (or an `Iroh` relay transport on native builds).

## Cross-Platform, Wasm & Android Implications

- Same Rust codebase compiles to `wasm32-unknown-unknown` (roughly `~6.6 MB` Brotli + `wasm-opt` for a full Bevy+GGRS demo, far smaller for a thin `#28437` ROC Arcade host) and native Linux/macOS/Windows/Android.

## Concrete Relevance to `developing-today/code`

- **`#28437` ROC Arcade Netplay**: Prototype **[`GGRS` + `Matchbox` WebRTC rollback netplay for `#28437` ROC Arcade](ggrs-matchbox-webrtc-rollback-netplay-for-roc-arcade.md)**—pure functional Roc `Model -> Input -> Model` transitions make snapshotting and deterministic re-simulation trivial!

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `GGRS` + `Matchbox` architecture (`matchbox_server` room scopes, `bevy_matchbox` `ggrs` feature, `bevy_ggrs` `wasm-bindgen` requirement, `ReadInputs` vs. `GgrsSchedule` 0..N execution per frame, `~6.6 MB` Brotli+`wasm-opt` Bevy Wasm build size) are verified from `johanhelsing.studio/posts/extreme-bevy`.

## Primary Citations

- [Johan Helsing — Extreme Bevy: P2P Web Game with Rust, `GGRS` & `Matchbox` Rollback Netcode](https://johanhelsing.studio/posts/extreme-bevy)
- [GitHub — `rollback-netcode` (`GGPO` & `Matchbox` + `GGRS` Ecosystem Reference)](https://github.com/someusername6/rollback-netcode/blob/main/CLAUDE.md)
