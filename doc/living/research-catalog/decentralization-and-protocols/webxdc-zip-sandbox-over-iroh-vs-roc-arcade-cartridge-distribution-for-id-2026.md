# Webxdc ZIP Sandbox over Iroh vs. ROC Arcade Cartridge Distribution for `id`

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b044`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

Delta Chat V2 (`2.48`–`2.69.1`) packages collaborative mini-apps as **zero-internet `.xdc` ZIP archives** that sync durable state via encrypted messages and ephemeral low-latency frames over **Iroh QUIC P2P** channels. What patterns from Webxdc transfer cleanly to **ROC Arcade** cartridges and `id`'s peer-to-peer content distribution?

## Architectural Comparison

| Capability           | Webxdc (`.xdc` in Delta Chat)                               | Holepunch Pear / Bare                         | Target Pattern for `id` / ROC Arcade                                               |
| :------------------- | :---------------------------------------------------------- | :-------------------------------------------- | :--------------------------------------------------------------------------------- |
| Artifact Format      | Single `.xdc` ZIP (HTML/JS/CSS + manifest)                  | Hyperdrive / Bare JS bundle                   | Content-addressed BLAKE3 bundle (`iroh-blobs`) or deterministic Roc/Wasm cartridge |
| Network Isolation    | Strict zero-internet sandbox; host mediates all I/O         | P2P Swarm access                              | Capability-gated host ABI (zero ambient network)                                   |
| Durable State Sync   | Append-only JSON updates via chat transport                 | Hypercore / Autobase multi-writer Merkle logs | Deterministic snapshot / CRDT log over Iroh                                        |
| Realtime Multiplayer | Ephemeral Iroh QUIC channels (proven up to Quake III Arena) | Direct P2P streams                            | Iroh ephemeral datagrams/streams with optional TURN/relay fallback for IP privacy  |

## Next Research Steps (`r1` -> `r2`)

1. Audit Delta Chat `2.65`–`2.69.1` Webxdc hardening patches (unfocused dialog suppression and locale-leak prevention) as a security checklist for any embedded WebView or Wasm cartridge host.
2. Compare `cmrelayinfo` capability discovery (advertising Iroh relay + TURN endpoints) against `fleet`'s relay discovery design.
3. Document explicit IP-privacy toggles (direct Iroh P2P vs. relay-only mode) so users understand latency vs. anonymity trade-offs.

## Related Research

- Primary deep dive: [Delta Chat V2 (`2.48`–`2.69.1`), Chatmail Relays & Webxdc Sandboxed P2P Mini-Apps over Iroh](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)
- Iroh transport layer: [Iroh 1.0 & `iroh-blobs` (`0.90`–`1.0`)](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
- P2P app delivery comparison: [Holepunch Hypercore 10, Autobase, Bare & Pear (2025–2026)](./holepunch-hypercore-10-autobase-bare-and-pear-2025-2026-multiwriter-merkle-logs-embeddable-js-runtime-and-p2p-app-delivery-2026.md)
