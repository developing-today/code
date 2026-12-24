# Starter: `iroh-blobs 0.105` `CrashConsistency` & Custom `Store::from_client` for `id`

- **Slug**: `iroh-blobs-0105-crash-consistency-and-custom-store-for-id-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b060`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [`iroh-blobs` 0.104.1–0.105.0 (Nov 2026 Refresh): `Store::from_client`, `CrashConsistency` & `irpc 1.0`](./iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh.md)
  - [NATS 2.15 JetStream Object Store vs. `iroh-blobs 0.105` Verified Streaming (2026)](./nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026.md)

## Goal

Migrate `id` and `Fleet` blob storage to `iroh-blobs 0.105.0` (`irpc 1.0`) with explicit `CrashConsistency` tiering and `iroh >= 1.4.2` security floor.

## Proposed Checks

1. **Durability Tiering**: Set `CrashConsistency::PowerLoss` for user-authored `id` vaults and `CrashConsistency::ProcessCrash` for ephemeral `Fleet`/Nix caches.
2. **Custom `Store::from_client` Prototype**: Wrap Cloudflare R2 / S3 or local `redb` behind an `irpc 1.0` client for verified BLAKE3/Bao read-through caching.
3. **Security & Memory Hygiene**: Pin `iroh >= 1.4.2` (`GHSA-9cgq-f6jg-g7w6`), migrate tag enumeration to `0.105.0` streaming tag listings, and audit provider event masks (now disabled by default).
