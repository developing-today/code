# p2panda: Local-First Rust Crates, Group Encryption & Access Control CRDT

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 2 — Decentralization & Protocols (`research-library-lane2-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

**p2panda** is a modular Rust suite for radically distributed, offline-first applications comprising `p2panda-net` (data-type-agnostic P2P networking, gossip, and sync), `p2panda-discovery` (confidential topic/node discovery), `p2panda-sync` (append-only log sync), `p2panda-blobs`, `p2panda-spaces`, `p2panda-encryption` (post-compromise security and optional forward secrecy for out-of-order, forked P2P groups), and `p2panda-auth` (convergent offline-first Access Control CRDT), powering real apps like **Reflection** (GTK + Loro CRDT), **Dash Chat** (Tauri iOS/Android/Desktop), and **rhio** ([p2panda.org](https://p2panda.org/), [p2panda Group Encryption](https://p2panda.org/2025/02/24/group-encryption.html)).

## Research Questions for `r2` Promotion

1. **`p2panda-auth` Concurrent Group Fork Resolution**: Analyze how `p2panda-auth`'s convergent Access Control CRDT resolves concurrent member add/remove operations without a central authority.
2. **`p2panda-encryption` vs. MLS / BeeKEM**: Compare key rotation overhead, pending out-of-order message buffers, and forward-secrecy guarantees in fragmented/offline mobile networks.
3. **Interoperability with Iroh & Loro**: Evaluate how `p2panda-net` pairs with Iroh QUIC transports and Loro CRDTs on Android/Wasm.

## Related Catalog Entries

- [Willow Protocol, Meadowcap & Confidential Sync](../protocols-standards/willow-meadowcap-meadowsync-protocol-suite.md)
- [CRDTs vs. Operational Transform](../topics-concepts/crdts-vs-operational-transform.md)

## Initial Sources

- [p2panda Official Site](https://p2panda.org/)
- [p2panda Blog — Local-First Group and Message Encryption (Feb 24, 2025)](https://p2panda.org/2025/02/24/group-encryption.html)
