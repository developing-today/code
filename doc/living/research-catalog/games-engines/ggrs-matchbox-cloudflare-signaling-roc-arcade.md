---
slug: ggrs-matchbox-cloudflare-signaling-roc-arcade
title: "Deploying a Matchbox WebRTC Signaling Server on Cloudflare Workers Durable Objects for GGRS Netplay"
category: games-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - ggrs-matchbox-rust-webrtc-rollback-netcode-wasm-2026.md
---

# Deploying a `Matchbox` WebRTC Signaling Server on Cloudflare Workers Durable Objects for `GGRS` Netplay

## Executive Summary

Hosting the WebSocket signaling room for [`GGRS` + `Matchbox` WebRTC rollback netplay](ggrs-matchbox-rust-webrtc-rollback-netcode-wasm-2026.md) on **Cloudflare Workers Durable Objects (with WebSocket Hibernation)** paired with **Cloudflare Realtime TURN** gives **`ROC Arcade`** a zero-ops, globally routed multiplayer control plane that stays inside Cloudflare's free/entry pricing tiers. Because Matchbox signaling only relays peer join/leave events, SDP offers/answers, and ICE candidates during match setup—before gameplay moves peer-to-peer over WebRTC DataChannels—WebSocket Hibernation eliminates idle compute duration billing, while Cloudflare Realtime TURN's **1,000 GB/month free tier** (`$0.05/GB` thereafter) easily absorbs symmetric-NAT/5G mobile relay fallback for tiny 60 Hz GGRS input packets.

## 1. Architecture, History & Evolution

- **Matchbox (`matchbox_socket` `0.15.x`) + `GGRS`**: `matchbox_socket` abstracts browser (`web-sys`) and native (`webrtc-rs`) WebRTC DataChannels into a full-mesh socket compatible with `GGRS` rollback netcode, delegating room discovery and SDP/ICE exchange to a lightweight JSON WebSocket signaling server (with community Rust/serverless reference work such as [`openkumite/openkumite`](https://github.com/openkumite/openkumite) and [`Phasal Matter` prior art](https://matter.phasal.science/prior-art)).
- **Cloudflare Durable Objects with WebSocket Hibernation**: Standard long-lived WebSocket servers on VMs or non-hibernating serverless containers bill continuously for idle memory. Durable Objects' WebSocket Hibernation API detaches idle WebSocket connections from the JS/Wasm isolate while keeping TCP sockets open at the edge, waking the Durable Object only when a signaling frame arrives ([Cloudflare Durable Objects Pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/)).
- **Cloudflare Realtime TURN (formerly Calls TURN)**: Provides Anycast TURN relays over UDP/TCP/TLS with short-lived REST-minted credentials, avoiding self-hosted `coturn` VPS maintenance and regional latency bottlenecks ([Cloudflare Realtime TURN Docs](https://developers.cloudflare.com/realtime/turn/)).

## 2. Mechanics, Protocols & State Models

### Room Topology & Matchbox Signaling Flow on a Durable Object

1. **Room Routing**: A stateless Cloudflare Worker authenticates optional room tokens / match IDs (`GET /room/<room_id>?next=<n>`) and routes all peers for `<room_id>` to a single named Durable Object (`idFromName(room_id)`), guaranteeing strong single-threaded ordering of room membership without external Redis/pub-sub.
2. **WebSocket Upgrade & Attachment**: The Durable Object accepts the socket via `state.acceptWebSocket(serverWs)`, assigns a UUID `PeerId`, persists `{ peerId, roomCap }` via `serverWs.serializeAttachment(...)` so state survives hibernation eviction, and sends the `IdAssigned(peer_id)` message followed by `NewPeer(other_id)` notifications to existing room members.
3. **SDP/ICE Relay (`Signal`)**: When a peer sends a `Signal { receiver, data }` JSON frame (SDP offer, SDP answer, or ICE candidate), the Durable Object wakes for a few milliseconds, looks up the target WebSocket via `state.getWebSockets()` + attachment metadata, forwards the JSON frame, and immediately returns to hibernation.
4. **Teardown / Post-Handshake Detach**: Once `GGRS` peers establish direct (or TURN-relayed) WebRTC DataChannels, clients either close the signaling WebSocket (zero ongoing state) or leave it hibernated for reconnect/re-negotiation at zero duration cost.

### Signaling & Relay Cost Model Comparison

| Component                                    | Free Tier Allowance                                              | Paid Plan Rate                                                                                                  | `ROC Arcade` 60 Hz Netplay Profile                                                   |
| :------------------------------------------- | :--------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------- |
| **Durable Objects (Requests)**               | `100,000` req/day (Free plan, SQLite DO)                         | `1M`/mo included + `$0.15/M` (`$5/mo` Workers Paid base); **20:1 ratio** on incoming WS messages, `$0` outgoing | ~15–30 incoming WS messages per 2-player match setup (~1 billable request per match) |
| **Durable Objects (Duration)**               | `13,000` GB-s/day                                                | `400,000` GB-s/mo included + `$12.50/M` GB-s (128 MB floor; **$0 while hibernating**)                           | Near-zero active duration once WebRTC DataChannels establish                         |
| **Cloudflare Realtime TURN**                 | **`1,000 GB/month` free** (shared across SFU, TURN & WS adapter) | **`$0.05/GB`** outbound egress (free if paired with Realtime SFU)                                               | Tiny GGRS input frames (~20–60 B @ 60 Hz ≈ 1.2–3.6 KB/s per player)                  |
| **Self-Hosted `matchbox_server` + `coturn`** | `$0` software license                                            | `$5–$20/mo` per regional VPS + bandwidth + TLS/cert ops                                                         | Higher latency outside single VPS region; manual failover                            |

_Sources_: [Cloudflare Durable Objects Pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/), [Cloudflare Workers Pricing](https://developers.cloudflare.com/workers/platform/pricing/), [Cloudflare Realtime TURN FAQ](https://developers.cloudflare.com/realtime/turn/faq/), and [Cloudflare Realtime Pricing](https://developers.cloudflare.com/realtime/sfu/platform/pricing/).

## 3. TURN Fallback Budget Math (Symmetric NAT & 5G Mobile)

Assuming a worst-case 2-player `GGRS` rollback match running at 60 Hz where **100% of traffic** falls back through Cloudflare Realtime TURN (e.g., both players behind symmetric CGNAT on 5G mobile) with 120-byte UDP/DTLS/SCTP framed packets per input tick:

- Per-player outbound rate: `120 B * 60 Hz = 7.2 KB/s` (`~25.9 MB/hour` per direction, `~51.8 MB/hour` total egress for a 2-player match).
- Against Cloudflare Realtime TURN's **`1,000 GB/month` free tier**, that supports roughly **`~19,300` full 2-player relayed match-hours/month at `$0`** before `$0.05/GB` billing begins (and real-world symmetric-NAT fallback rates are typically only 10–25% of matches, stretching the free tier well past 75,000 match-hours/month).

## 4. Failure Modes & Operational Gotchas

1. **Non-Hibernating In-Memory Maps Lost on Eviction**: Storing active `PeerId -> WebSocket` maps only in JS/Rust instance variables breaks as soon as Cloudflare hibernates the Durable Object. Always store `peerId` and room metadata on the WebSocket via `serializeAttachment()` / `deserializeAttachment()` (or SQLite-backed DO storage) so state reconstructs cleanly on wake.
2. **Protocol Drift Against `matchbox_socket`**: Because `matchbox_socket` expects exact serde-tagged JSON variants (`IdAssigned`, `NewPeer`, `PeerLeft`, `Signal`), upgrading `matchbox_socket` without pinning/contract-testing the Durable Object's JSON schema can silently break room handshakes. Writing the Durable Object in Rust (`workers-rs` reusing `matchbox_protocol` types) or running a golden JSON fixture test in CI prevents wire drift.
3. **TURN Credential Abuse / Open Relay Risk**: Never embed static TURN API tokens in browser/Wasm builds. Mint short-lived ephemeral ICE credentials (`ttl` e.g. 1–4 hours) from the Cloudflare Worker only after validating a room token or rate-limited session.
4. **Shared Realtime Free-Tier Pool**: Cloudflare's `1,000 GB/month` free allowance is shared across Realtime SFU, TURN, and WebSocket adapter usage on the same Cloudflare account ([Cloudflare Realtime Pricing](https://developers.cloudflare.com/realtime/sfu/platform/pricing/))—heavy SFU video streaming on the same account would eat into TURN's free headroom.
5. **Workers Free Plan SQLite Constraint**: On the Workers Free plan, only **SQLite-backed Durable Objects** are supported (KV-backed DOs require Workers Paid; [Cloudflare DO Pricing Docs](https://github.com/cloudflare/cloudflare-docs/blob/production/src/content/partials/durable-objects/durable-objects-pricing.mdx)).

## 5. Cross-Platform, Wasm & Android Implications

- **Browser (`Launchpad` / Wasm)**: `matchbox_socket` uses the browser's native `RTCPeerConnection` + `WebSocket`, requiring zero extra Wasm crypto/ICE bundle bloat and connecting directly to the `wss://` Durable Object endpoint.
- **Android & Desktop (`Roc` Native Hosts)**: Native `matchbox_socket` (`webrtc-rs`) speaks the identical JSON signaling protocol over `wss://` and consumes the same ephemeral Cloudflare Realtime TURN ICE servers, enabling seamless browser-vs-Android and desktop-vs-Android rollback crossplay.

## 6. Epistemic Boundary: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - Cloudflare Durable Objects bill `$0` compute duration while hibernating, apply a 20:1 billing ratio to incoming WebSocket messages (`$0` outgoing), include `1M` requests/mo and `400,000 GB-s/mo` on Workers Paid (`$0.15/M` req, `$12.50/M GB-s`), and support SQLite-backed DOs on Workers Free ([Cloudflare DO Pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/); [DO Pricing Source](https://github.com/cloudflare/cloudflare-docs/blob/production/src/content/partials/durable-objects/durable-objects-pricing.mdx)).
  - Cloudflare Realtime TURN provides `1,000 GB/month` free egress (shared with SFU/WS adapter) and `$0.05/GB` thereafter ([Cloudflare Realtime TURN FAQ](https://developers.cloudflare.com/realtime/turn/faq/); [Realtime Pricing](https://developers.cloudflare.com/realtime/sfu/platform/pricing/)).
- **Vendor / Author Claims**:
  - Third-party cost comparisons citing `$15–$30/mo` for Durable Objects vs. `~$407/mo` for AWS API Gateway WebSocket + Lambda reflect specific auction workloads rather than game signaling ([CloudlessLabs](https://cloudlesslabs.com/stack/cloudflare-durable-objects/)).
- **Speculation / Open Validation**:
  - Exact symmetric-NAT TURN fallback percentage for our player base and whether `workers-rs` compiles `matchbox_protocol` cleanly to `wasm32-unknown-unknown` without feature-flag patches need a live Worker prototype test.

## 7. Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Roc` & `ROC Arcade`**: **Adopt a Cloudflare Workers Durable Object (WebSocket Hibernation) + Cloudflare Realtime TURN** as the standard netplay signaling & NAT-traversal layer for all `GGRS`-enabled arcade cartridges, eliminating dedicated signaling VPS upkeep.
- **`Launchpad`**: Serves browser Wasm cartridges and mints short-lived room + TURN credentials from the same Cloudflare edge zone, enabling instant link-shareable 2-player lobbies.
- **`id`, `Super` & `Fleet`**: `id` peer-to-peer WebRTC fallback (when QUIC/Iroh relays are blocked in browser environments) can reuse the exact same Hibernating DO signaling pattern; `Super` and `Fleet` need no always-on signaling daemon.

## 8. Primary Citations

1. [Cloudflare Docs — Durable Objects Pricing & WebSocket Hibernation](https://developers.cloudflare.com/durable-objects/platform/pricing/)
2. [Cloudflare Docs — Workers & R2 Platform Pricing](https://developers.cloudflare.com/workers/platform/pricing/)
3. [Cloudflare Docs — Realtime TURN Service Overview](https://developers.cloudflare.com/realtime/turn/)
4. [Cloudflare Docs — Realtime TURN FAQ (1,000 GB Free Tier & `$0.05/GB`)](https://developers.cloudflare.com/realtime/turn/faq/)
5. [Cloudflare Docs — Realtime Platform Pricing (Shared Free Allowance)](https://developers.cloudflare.com/realtime/sfu/platform/pricing/)
6. [GitHub — `openkumite/openkumite` (GGRS + Matchbox Reference)](https://github.com/openkumite/openkumite)
7. [CloudlessLabs — Cloudflare Durable Objects Pricing, Gotchas and Fixes (Nov 2026)](https://cloudlesslabs.com/stack/cloudflare-durable-objects/)
