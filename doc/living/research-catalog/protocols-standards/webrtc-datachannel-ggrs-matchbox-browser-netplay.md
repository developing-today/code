# WebRTC DataChannel & Matchbox Signaling for Browser Rollback Netplay

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Scope & Why It Matters

Browser WebAssembly games cannot open raw UDP sockets, yet rollback netcode ([GGPO & GGRS](../protocols-standards/ggpo-ggrs-rollback-netcode-deterministic-arcade.md)) requires unordered, unreliable low-latency datagrams to avoid TCP head-of-line blocking. **WebRTC DataChannels** configured with `ordered: false` and `maxRetransmits: 0` provide UDP-like SCTP transport in browsers and native apps, while **Matchbox** supplies a lightweight signaling + socket abstraction compatible with GGRS ([gschup/ggrs](https://github.com/gschup/ggrs)).

## Research Questions for `r2` Promotion

1. **Signaling on Cloudflare Workers / Durable Objects**: Design a minimal room-code signaling server using Durable Objects WebSockets to replace always-on Matchbox signaling servers.
2. **NAT Traversal & TURN Fallback Costs**: Measure ICE/STUN success rates vs. Cloudflare Calls/TURN relay latency for symmetric mobile/cellular NATs on Android.
3. **WebRTC DataChannel vs. WebTransport Unreliable Datagrams**: Compare client-server QUIC datagrams against P2P WebRTC DataChannels for 2–4 player arcade sessions ([WebTransport & WebRTC](../protocols-standards/webtransport-webrtc.md)).

## Related Catalog Entries

- [GGPO & GGRS Rollback Netcode](../protocols-standards/ggpo-ggrs-rollback-netcode-deterministic-arcade.md)
- [WebTransport & WebRTC](../protocols-standards/webtransport-webrtc.md)
- [Latency Ladder](../crosscutting/latency-ladder.md)

## Initial Sources

- [gschup/ggrs (GitHub)](https://github.com/gschup/ggrs)
