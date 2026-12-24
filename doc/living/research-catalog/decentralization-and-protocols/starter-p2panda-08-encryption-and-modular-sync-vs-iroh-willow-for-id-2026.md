# Starter Draft: `p2panda 0.8` Encryption & Modular Sync vs. Iroh/Willow for `id`

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b050`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [`p2panda` `v0.6`–`v0.8` & `v1.0-rc` Deep Dive](./p2panda-v06-to-v08-and-v1-rc-2025-2026-modular-rust-crates-core-net-stream-encryption-and-archiving-aquadoggo-2026.md)

## Concrete Evaluation Plan for `id`

1. **Isolate `p2panda-encryption v0.8.3`**: Prototype using `p2panda-encryption` solely as the offline-first group E2EE layer (PCS without historical FS for late-joining workspace members) over [`iroh 1.0`](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md) transport and `iroh-blobs` storage.
2. **Skip Legacy `aquadoggo`**: Do not pull archived `aquadoggo`/`shirokuma` AGPL-3.0 components; evaluate only the modular `0.8.x`+ crates ahead of `p2panda v1.0.0`.
