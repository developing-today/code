# Starter Draft: Eg-walker Event-Graph Replay vs. Loro v1.5+ Moveable Tree for id

- **Slug**: `eg-walker-and-loro-15-moveable-tree-for-id-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b052`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Loro CRDT (v1.5+) & Eg-walker / Diamond Types (Late-2026 Refresh)](./loro-crdt-and-diamond-types-late-2026-refresh.md)

## Open Questions to Verify in Next Pass

1. **Loro `v1.5+` Wasm Footprint vs. Automerge `0.12`**: Benchmark compressed Wasm bundle size, cold-load time, and RAM usage on a 100k-edit workspace trace for `id` Web.
2. **Moveable Tree Sync over Iroh `1.0`**: Prototype syncing a Loro `Moveable Tree` directory/outline graph over an Iroh `1.0` QUIC stream with BLAKE3 chunked snapshots.
3. **Byzantine / Permission Layer**: Determine whether Loro document updates should be wrapped inside Keyhive / Willow Meadowcap capability envelopes for untrusted P2P peers.
