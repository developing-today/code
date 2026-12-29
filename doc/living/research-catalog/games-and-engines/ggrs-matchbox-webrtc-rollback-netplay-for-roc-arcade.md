---
slug: ggrs-matchbox-webrtc-rollback-netplay-for-roc-arcade
title: "Prototyping GGRS + Matchbox WebRTC Rollback Netplay for #28437 ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-02-01"
related_items:
  - ggrs-and-matchbox-rust-wasm-deterministic-rollback-netcode-over-webrtc-2026.md
---

# Prototyping `GGRS` + `Matchbox` `WebRTC` Rollback Netplay for `#28437` ROC Arcade

## Executive Summary

Combining **GGRS** (pure-Rust GGPO rollback netcode) with **Matchbox** (`matchbox_socket` over unreliable WebRTC DataChannels) gives 2–4 player `#28437` **ROC Arcade** games sub-frame local input responsiveness directly in the browser, desktop, and Android without running a stateful authoritative game simulation server ([Johan Helsing — Extreme Bevy](https://johanhelsing.studio/posts/extreme-bevy)). Because a pure Roc game loop (`step : Model, Inputs -> Model`) has no ambient mutable state, implicit RNG, or system clock access, it maps cleanly onto GGRS's snapshot-and-resimulate contract—provided the `Model` avoids non-deterministic floating-point edge cases across x86-64, ARM64, and WebAssembly.

For matchmaking and WebRTC ICE/SDP signaling, replacing a self-hosted `matchbox_server` VM with a **Cloudflare Workers Durable Object** using the **WebSocket Hibernation API** eliminates idle server costs (zero duration billing while hibernating, `20:1` incoming WebSocket message billing ratio, and `100,000` free requests/day on the free tier) while keeping peer-to-peer game traffic entirely off the edge once the WebRTC DataChannel connects ([Cloudflare Durable Objects Pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/)).

## History & Evolution

1. **GGPO & Fighting-Game Rollback (2006–2019)**: Tony Cannon's GGPO popularized speculative local execution with deterministic state snapshots and rollback resimulation on late remote inputs, replacing sluggish lockstep delay-based netcode for 2–4 player action games.
2. **GGRS & Matchbox for Rust + Wasm (2021–2026)**: `GGRS` re-implemented GGPO in pure Rust with zero C++ dependencies, while `matchbox_socket` (reaching `0.15.0` in 2026) wrapped browser `RTCPeerConnection` and native `webrtc-rs` behind a single unreliable DataChannel socket abstraction so one Rust/Wasm build runs natively and in browsers ([Johan Helsing — Extreme Bevy](https://johanhelsing.studio/posts/extreme-bevy)).
3. **Serverless WebRTC Signaling (2024–2026)**: Because WebRTC intentionally leaves signaling out of scope ([WebRTC Peer Connections Guide](https://webrtc.org/getting-started/peer-connections), [MDN WebRTC Signaling](https://developer.mozilla.org/en-US/docs/Web/API/WebRTC_API/Signaling_and_video_calling)), lightweight WebSocket rooms moved from always-on VPS daemons (`matchbox_server`) to hibernating edge actors (Cloudflare Durable Objects) that wake only for the ~1–2 second SDP offer/answer and trickle-ICE exchange.

## Architecture & Protocol Mechanics

### End-to-End Session Lifecycle

1. **Lobby & Signaling (WebSocket)**: Each client connects to `wss://<edge-host>/room/<game_id>?next=<player_count>` (using a `matchbox_server` instance or a protocol-compatible Cloudflare Durable Object). The server assigns each peer a UUID and relays JSON SDP `offer`, `answer`, and `ice-candidate` messages between room peers ([MDN WebRTC Signaling](https://developer.mozilla.org/en-US/docs/Web/API/WebRTC_API/Signaling_and_video_calling)).
2. **ICE / NAT Traversal (STUN/TURN)**: Peers gather ICE candidates via STUN (and optionally Cloudflare Calls TURN for symmetric corporate/cellular NATs) and establish an **unreliable, unordered WebRTC DataChannel** (`maxRetransmits: 0`, `ordered: false`) to avoid TCP-like head-of-line blocking.
3. **GGRS Rollback Loop (60 Hz Fixed Timestep)**:
   - On frame `N`, the host reads local input, packs it into a fixed-size bitmask (`u16` / `u32`), and sends redundant input history over the DataChannel.
   - GGRS emits `GgrsRequest::SaveGameState`, `GgrsRequest::LoadGameState`, and `GgrsRequest::AdvanceFrame` callbacks.
   - The Rust/Wasm host invokes Roc's pure `step(model, inputs) -> model` and computes a fast 64-bit checksum (e.g., `xxHash64` / `FNV-1a`) over the serialized `Model` bytes to detect desyncs via GGRS's `desync_detection` mode.
4. **Signaling Teardown**: Once all peer DataChannels reach `connected`, the signaling WebSocket can close (or hibernate in a Durable Object) until a rematch or peer reconnect is needed.

### Pure Roc `Model` Determinism Across x86-64, ARM64, and Wasm

Bit-identical cross-architecture simulation is the hardest requirement of rollback netcode. Even though WebAssembly specifies IEEE-754 arithmetic, **floating-point bit-identity is not guaranteed across x86-64, ARM64, and Wasm** ([WebAssembly Design Issue #1463](https://github.com/WebAssembly/design/issues/1463)):

| Hazard                                    | Why Cross-Arch Desync Happens                                                                                              | Deterministic Roc Arcade Policy                                                                                                                   |
| :---------------------------------------- | :------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------ |
| **NaN sign & payload bits**               | On `0.0 / 0.0`, x86 sets the NaN sign bit to `1` while ARM sets it to `0`; Wasm permits non-deterministic NaN bit patterns | Ban `F32`/`F64` from gameplay `Model`; use signed fixed-point integers (`I64` / `I32` Q16.16 or Q24.8)                                            |
| **Fused Multiply-Add (FMA)**              | Native LLVM codegen on ARM64/x86-AVX2 may contract `a * b + c` differently from Wasm scalar ops                            | Integer-only physics (`vel`, `pos`, AABB/circle collisions via squared integer distances)                                                         |
| **Transcendentals (`sin`/`cos`/`atan2`)** | `libm` implementations vary by 1 ULP across glibc, musl, Apple libSystem, and browser JS/Wasm math                         | Precomputed integer lookup tables (LUTs, e.g., 256-entry or 1024-entry `I32` sine table) baked into the Roc module                                |
| **Iteration order & RNG**                 | Hash map iteration order or host-seeded RNG diverges across peers                                                          | Store entities in deterministic `List` / fixed-slot arrays sorted by entity ID; derive `xorshift64*` / `PCG32` PRNG state strictly inside `Model` |

Because Roc's pure `Model` is already immutable value data passed across the platform ABI, serializing the integer-only `Model` into a canonical little-endian byte buffer makes GGRS snapshot save/load trivial and guarantees identical state hashes across desktop Linux/macOS, Android ARM64, and browser Wasm.

## Signaling Comparison: `matchbox_server` vs. Cloudflare Durable Objects

| Dimension              | Self-Hosted `matchbox_server`                                    | Cloudflare Durable Object (WebSocket Hibernation)                                                                                                                                                                                                                                                 |
| :--------------------- | :--------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Protocol compatibility | Native `matchbox_socket` wire protocol out of the box            | Requires ~100–150 lines of TypeScript/Rust Worker shim implementing Matchbox's `IdAssigned`, `NewPeer`, `PeerLeft`, and `Signal` JSON messages                                                                                                                                                    |
| Idle cost              | Always-on VM/container (`$4–10/mo` or homelab uptime dependency) | `$0` compute duration while hibernating; Free plan includes `100,000` req/day & `13,000 GB-s/day`; Paid (`$5/mo` base) includes `1M` req/mo + `400k GB-s/mo` with `20:1` incoming WS message ratio ([Cloudflare DO Pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/)) |
| Global latency         | Single region (unless multi-region fleet deployed)               | Edge-routed near the room creator; signaling only runs during handshake                                                                                                                                                                                                                           |
| Auth & Abuse Control   | Open by default unless fronted by reverse proxy                  | Native Worker middleware can verify `id` JWTs, rate-limit rooms, and mint short-lived TURN credentials                                                                                                                                                                                            |
| Operational overhead   | TLS certs, reverse proxy, systemd/K8s upkeep                     | Zero server patching; declarative Wrangler deployment                                                                                                                                                                                                                                             |

## Failure Modes & Operational Gotchas

1. **Silent Wasm Connection Drops**: When compiling `bevy_ggrs` or `matchbox_socket` for `wasm32-unknown-unknown`, omitting `features = ["wasm-bindgen"]` compiles cleanly in some configurations but causes WebRTC signaling connections to drop silently at runtime ([Johan Helsing — Extreme Bevy](https://johanhelsing.studio/posts/extreme-bevy)).
2. **Symmetric NAT / Corporate Firewalls**: Roughly 10–15% of consumer mobile/enterprise networks sit behind symmetric NATs where STUN-only hole punching fails. Without a TURN fallback (with ephemeral HMAC credentials issued by the signaling Worker), those players stall indefinitely in `connecting`.
3. **Browser Background Tab Throttling**: Browsers throttle `requestAnimationFrame` and timers in background tabs to `<= 1 Hz`. If one player alt-tabs, their local frame counter falls behind, triggering GGRS time-sync stalls or disconnects unless the host detects tab visibility changes and gracefully forfeits or pauses.
4. **Rollback Audio/VFX Double-Triggers**: Resimulating frames `N-4..N` re-runs collision events. Gameplay `Model` must emit **idempotent frame-tagged events** (or compute audio/particle triggers only when a frame is confirmed or diffed against the last rendered frame) so explosions do not fire 4 times in 16 ms.
5. **Large `Model` Snapshot Overhead**: GGRS saves a snapshot every frame (typically keeping a ring buffer of 8–16 frames). Keep static level geometry and sprite atlases outside `Model` so per-frame snapshots stay under `4–32 KB` and copy in `< 50 µs` on Wasm.

## Cross-Platform, Wasm & Android Implications

- **Unified Host Shim**: A thin Rust platform host (`roc-arcade-host`) can link `ggrs` + `matchbox_socket` once and target `wasm32-unknown-unknown` (browser via `web-sys` WebRTC), Linux/macOS desktop, and Android (`aarch64-linux-android` via native WebRTC or WebView), running the exact same compiled Roc game logic everywhere.
- **Mobile Battery & Cellular Jitter**: On Android over LTE/5G, packet jitter is higher than wired Ethernet; exposing a configurable `input_delay` (1–2 frames) alongside a `max_prediction` window (6–8 frames) smooths visual teleports without hurting perceived responsiveness.

## Epistemic Status

| Category                         | Claims                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| :------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Verified Facts**               | WebRTC intentionally leaves signaling out of scope and exchanges SDP offers/answers + ICE candidates over a developer-chosen transport such as WebSocket; Cloudflare Durable Objects Paid plan includes `1M` requests/mo (`+$0.15/M`) and `400,000 GB-s/mo` (`+$12.50/M GB-s`) with no duration billing during WebSocket hibernation and a `20:1` incoming WS message ratio (Free plan: `100,000` req/day, `13,000 GB-s/day`); x86 and ARM produce opposite NaN sign bits on `0.0/0.0` and Wasm permits non-deterministic NaN bit patterns; `bevy_ggrs` requires `wasm-bindgen` feature on Wasm. |
| **Vendor / Author Claims**       | Johan Helsing's Extreme Bevy series demonstrates that `GGRS` + `matchbox_socket` enables full-mesh P2P rollback across native and Wasm targets with sub-frame local input feel and minimal signaling state.                                                                                                                                                                                                                                                                                                                                                                                      |
| **Speculation / Open Questions** | Exact per-frame serialization latency of a Roc `Model` across the Roc-to-Rust C/Wasm ABI under 8-frame rollback bursts on mid-range Android devices; whether a 4-player full-mesh P2P topology needs an optional relay fallback for >4-player `#28437` ROC Arcade party modes.                                                                                                                                                                                                                                                                                                                   |

## Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Roc` (`#28437` ROC Arcade)**: Pure functional `step(Model, Inputs) -> Model` with integer/fixed-point math makes Roc an unusually clean fit for GGRS rollback—no hidden global state or accidental mutation can poison resimulation.
- **`Launchpad`**: Serves the browser Wasm build and hosts the room-join URLs (`/play/<slug>?room=<code>`), passing authenticated room tokens into the Matchbox signaling endpoint.
- **`id`**: Issues short-lived room-join tokens and ephemeral TURN credentials via the Cloudflare Worker signaling shim so anonymous abuse cannot burn TURN bandwidth or hijack match lobbies.
- **`Super` & `Fleet`**: `Fleet` CI can run automated cross-architecture determinism tests (executing identical 10,000-frame input replays on x86-64, ARM64, and `wasmtime` and asserting bit-identical `Model` hashes on every PR), while `Super` can store compact replay input logs in R2 for match verification and leaderboards.

## Related Catalog Entries

- [GGRS & Matchbox: Rust/Wasm Deterministic Rollback Netcode over WebRTC (2026)](ggrs-and-matchbox-rust-wasm-deterministic-rollback-netcode-over-webrtc-2026.md)

## Primary Citations

- [Johan Helsing — Extreme Bevy (`GGRS` + `Matchbox`)](https://johanhelsing.studio/posts/extreme-bevy)
- [WebRTC.org — Getting Started with Peer Connections](https://webrtc.org/getting-started/peer-connections)
- [MDN Web Docs — WebRTC Signaling and Video Calling](https://developer.mozilla.org/en-US/docs/Web/API/WebRTC_API/Signaling_and_video_calling)
- [Cloudflare Docs — Durable Objects Pricing & WebSocket Hibernation](https://developers.cloudflare.com/durable-objects/platform/pricing/)
- [WebAssembly Design Issue #1463 — NaN Canonicalization & Cross-Arch Float Determinism](https://github.com/WebAssembly/design/issues/1463)
