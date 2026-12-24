# WebXDC Dual-Channel Durable + Ephemeral Iroh Pattern for id & ROC Arcade (Starter Draft)

- **Slug**: `webxdc-dual-channel-iroh-pattern-for-id-and-roc-arcade-starter`
- **Category**: Local-First Mini-Apps & P2P Privacy UX
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Delta Chat WebXDC Realtime Channels over Iroh & Broadcast-Channel P2P Privacy Semantics (2026)](./webxdc-realtime-iroh-channels-and-broadcast-privacy-semantics-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Apply WebXDC's thin host-API split to `id` collaborative rooms and ROC Arcade multiplayer:

1. **Durable vs. Ephemeral Planes**: Keep offline-first state sync separate from lazy, forward-secret Iroh realtime channels.
2. **Broadcast Privacy Gate**: Require explicit user opt-in (or relay-only mode) before opening subscriber-to-subscriber Iroh swarms in public/broadcast rooms.
