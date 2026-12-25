# bao-tree Bitfield Persistence & Willow'25 Sync Benchmark for id (Starter Draft)

- **Slug**: `bao-tree-bitfield-persistence-and-willow25-sync-benchmark-for-id-starter`
- **Category**: Verified Blob Storage & Set Reconciliation
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [bao-tree BLAKE3 Verified Streaming Storage Internals & Willow'25 / Earthstar 11 Status (2026)](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Validate storage and sync trade-offs for large `id` / `fleet` content-addressed stores:

1. **Crash-Safe Bitfield Resumption**: Measure cold-start resume latency on multi-GB partial blobs using 16 KiB `bao-tree` outboards plus persisted `.bitfield` files vs. full BLAKE3 re-verification.
2. **Willow'25 over Iroh**: Prototype 3D `(subspace, path, timestamp)` range reconciliation over Iroh QUIC streams without depending on Earthstar 11's discovery layer.
