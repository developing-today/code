# Starter: `p2panda-discovery` PSI-Hash & `p2panda-blobs` vs. `iroh-blobs` for `id`

- **Slug**: `p2panda-discovery-psi-and-blobs-vs-iroh-for-id-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b060`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [`p2panda-discovery` Confidential Topics & `p2panda-blobs` (2026)](./p2panda-discovery-confidential-topics-and-p2panda-blobs-2026.md)
  - [p2panda 0.8 Hackable Sync API, Session Authoriser & Blobs (2026)](./p2panda-08-hackable-sync-api-session-authoriser-and-blobs-2026.md)
  - [`iroh-blobs` 0.104.1–0.105.0 (Nov 2026 Refresh): `Store::from_client`, `CrashConsistency` & `irpc 1.0`](./iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh.md)

## Goal

Evaluate embedding `p2panda-discovery` (standalone PSI-hash + random walk) over `id`'s `iroh` E2EE transport for confidential workspace/topic discovery while keeping `iroh-blobs 0.105` as the primary blob engine.

## Proposed Checks

1. **High-Entropy Topic IDs**: Enforce 256-bit random/HKDF-derived topic IDs so salted PSI hashes cannot be dictionary-attacked.
2. **Allow-List + Disabled-by-Default mDNS**: Pair confidential discovery with peer allow-lists and require explicit opt-in before enabling LAN mDNS (aligning with Android 17 `ACCESS_LOCAL_NETWORK`).
3. **Blob Engine Boundary**: Benchmark `iroh-blobs 0.105` vs. `p2panda-blobs 0.8.3` only if non-IP / offline-sneakernet blob transport becomes a hard requirement.
