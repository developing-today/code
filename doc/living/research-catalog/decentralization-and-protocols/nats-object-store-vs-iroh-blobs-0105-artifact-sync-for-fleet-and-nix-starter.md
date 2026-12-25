# NATS Object Store vs. `iroh-blobs` 0.105 Artifact Sync for `fleet` and Nix (Starter Draft)

- **Slug**: `nats-object-store-vs-iroh-blobs-0105-artifact-sync-for-fleet-and-nix-starter`
- **Category**: Artifact Distribution & Hybrid Control/Data Planes
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [NATS 2.15 JetStream Object Store vs. `iroh-blobs` 0.105.0 Verified Streaming (2026)](./nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026.md)
  - [NATS Server 2.14–2.15 (2026 Refresh)](./nats-server-214-to-215-2026-refresh-fast-batch-publish-server-scheduling-leafnode-reload-safe-stream-moves-and-pq-mldsa-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Pairing **NATS 2.15** metadata `watch` events (`$O.<BUCKET>.M.>`) for lightweight cluster coordination with **`iroh-blobs` `0.105+`** (`Store::from_client` + `CrashConsistency::PowerLoss`) for large Nix NAR/store-path payloads avoids NATS `max_payload`/512 MB limits while preserving sub-second fleet invalidation.

## Open Questions & Prototype Plan

1. Prototype a custom `Store::from_client` backend in `iroh-blobs 0.105.0` backed by R2/local Nix store paths.
2. Measure end-to-end throughput and crash-recovery latency of `CrashConsistency::ProcessCrash` vs. `PowerLoss` on NVMe homelab nodes.
3. Define the exact artifact-size threshold (e.g., 16 MB vs. 64 MB) where `fleet` switches from NATS Object Store to `iroh-blobs`.
