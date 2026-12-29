# p2panda-spaces, UniFFI & Offline Transport Evaluation for id (Starter Draft)

- **Slug**: `p2panda-spaces-uniffi-and-offline-transport-evaluation-for-id-starter`
- **Category**: Local-First Group Encryption & Constrained Transports
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [p2panda Modular Rust Stack: p2panda-spaces, p2panda-encryption, p2panda-auth & Multi-Transport Sync (Late 2026 Refresh)](./p2panda-modular-rust-crates-spaces-encryption-and-non-internet-sync-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Benchmark `p2panda` modular crates as a reference or optional component alongside `id`'s Iroh stack:

1. **Group Encryption Comparison**: Compare `p2panda-spaces` / `p2panda-encryption` (post-compromise security + optional forward secrecy) and `p2panda-auth` against Keyhive and OpenMLS for multi-device `id` workspaces.
2. **Constrained-Link Prototyping**: Evaluate `p2panda-core` CBOR/Ed25519/BLAKE3 framing and `p2panda-ffi` (UniFFI) for Android/BLE or LoRa local sync experiments.
