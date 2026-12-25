# Delta Chat WebXDC Realtime Channels over Iroh & Broadcast-Channel P2P Privacy Semantics (2026)

- **Slug**: `webxdc-realtime-iroh-channels-and-broadcast-privacy-semantics-2026`
- **Category**: Sandboxed Local-First Mini-Apps, Iroh P2P & Privacy Semantics
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [WebXDC Dual-Channel Durable + Ephemeral Iroh Pattern for id & ROC Arcade Starter](./webxdc-dual-channel-iroh-pattern-for-id-and-roc-arcade-starter.md)
  - [Delta Chat v2.24.8–2.69.1 Chatmail Relays & WebXDC over Iroh (2026)](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)
  - [WebXDC ZIP Sandbox over Iroh vs. ROC Arcade Cartridge Distribution for id (2026)](./webxdc-zip-sandbox-over-iroh-vs-roc-arcade-cartridge-distribution-for-id-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

**Delta Chat**'s **WebXDC** architecture demonstrates a clean dual-plane model for sandboxed local-first mini-apps (funded in part via NLnet / European Commission NGI): durable, offline-first state updates travel via `webxdc.sendUpdate()` over the host messenger transport (email/XMPP), while low-latency ephemeral state (collaborative cursors, drawing, games, ephemeral side-chats) runs over **`webxdc.joinRealtimeChannel()`** backed by **Iroh** (`deltachat::peer_channels`) using ephemeral P2P identities and forward-secret encryption ([Delta Chat Realtime P2P](https://delta.chat/en/2024-11-20-webxdc-realtime)). A **December 14, 2026** maintainer clarification exposed an important privacy nuance when WebXDC apps run inside **broadcast channels**: realtime Iroh channels intentionally allow **subscribers to connect P2P to one another even when the channel owner is offline**, meaning subscriber participation can reveal online peers unless gated carefully ([Delta Chat Forum Dec 14, 2026](https://forum.delta.chat/t/realtime-channels-in-webxdc-apps-shared-in-a-channel/6158)).

## 2. Dual-Plane Architecture & Iroh Bootstrap

| Plane / API                                                                 | Transport & Persistence                                                                                                                       | Lifecycle & Privacy Properties                                                                                                                                                                                                                                                                                  |
| --------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Durable Plane (`webxdc.sendUpdate`)**                                     | Host messenger channel (email in Delta Chat; XMPP in Cheogram/Monocles); persisted and merged offline-first                                   | Works asynchronously when peers are never online simultaneously; late joiners converge cleanly ([Delta Chat Realtime P2P](https://delta.chat/en/2024-11-20-webxdc-realtime))                                                                                                                                    |
| **Ephemeral Plane (`webxdc.joinRealtimeChannel` / `realtimeChannel.send`)** | **Iroh** P2P (direct QUIC with Iroh relay STUN/TURN fallback); triggered lazily only when a user opens an app calling `joinRealtimeChannel()` | Host sends an E2EE system message containing an **Iroh Ticket**; uses **ephemeral P2P identity** and **forward-secret encryption**; zero network traffic for group members who do not open the app ([Delta Chat Realtime P2P](https://delta.chat/en/2024-11-20-webxdc-realtime))                                |
| **Broadcast-Channel Mode (Dec 2026)**                                       | Experimental; subscribers join the same Iroh realtime channel directly without requiring the channel owner to be online                       | Enables multiplayer games/apps among broadcast subscribers, **but leaks subscriber-to-subscriber presence/IP topology**; apps should inspect special channel/sender-device flags before auto-joining ([Delta Chat Forum](https://forum.delta.chat/t/realtime-channels-in-webxdc-apps-shared-in-a-channel/6158)) |

## 3. Trade-Offs & Failure Modes

- **Presence & IP Leakage in Asymmetric Broadcast Groups**: In private 1:1 or small trusted chats, sharing an Iroh Ticket among participants matches user expectations. In a one-to-many broadcast channel where subscribers expect anonymity from each other, opening a shared Iroh realtime swarm breaks subscriber privacy unless explicitly opt-in.
- **Freedom of Exit via Thin Host API**: Because WebXDC mini-apps call only `webxdc.sendUpdate()` and `joinRealtimeChannel()` without knowing whether Iroh, WebRTC, or another transport sits underneath, hosts can swap P2P stacks without rewriting apps ([Delta Chat Realtime P2P](https://delta.chat/en/2024-11-20-webxdc-realtime)).

## 4. Cross-Platform, Wasm & Android Implications

- **Lazy P2P Activation on Mobile**: Starting the Iroh node and exchanging tickets only when a user actually opens a realtime mini-app avoids draining Android/iOS battery for background chats.

## 5. Concrete Relevance to `developing-today/code` (`id` & ROC Arcade)

- **Clean Split for `id` Collaborative & Arcade Rooms**: Separating durable CRDT/state updates (`sendUpdate`-style) from lazy, ephemeral, forward-secret Iroh realtime channels lets `id` and ROC Arcade multiplayer rooms stay offline-first while keeping idle memory/battery cost at zero.
- **Explicit Privacy Gate for Broadcast/Public Rooms**: Never auto-join a peer-to-peer Iroh realtime mesh inside an anonymous/broadcast room without an explicit user consent prompt or relay-only privacy flag.

## 6. Verification & Epistemic Notes

- **Verified Facts**: `webxdc.sendUpdate()`, `webxdc.joinRealtimeChannel()`, `realtimeChannel.send()`, lazy E2EE Iroh Ticket exchange, ephemeral P2P identity + forward-secret encryption, `deltachat::peer_channels`, NLnet/NGI funding, and the Dec 14, 2026 maintainer confirmation that broadcast-channel WebXDC realtime channels connect subscribers P2P even when the owner is offline (plus experimental channel/sender flags) are verified directly from `delta.chat` and `forum.delta.chat`.
