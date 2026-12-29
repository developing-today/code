# Starter: RFC 10069 Multipath QUIC & `noq` Path Policy for `id` and `Fleet`

- **Slug**: `quic-multipath-rfc-10069-and-noq-path-policy-for-id-and-fleet-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b060`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Multipath QUIC (`RFC 10069` / `draft-ietf-quic-multipath-21`) & Rust QUIC Implementations (2026)](./draft-ietf-quic-multipath-rfc-10069-and-rust-quic-implementations-2026.md)
  - [`noq` QUIC & `iroh-blobs` 1.0 Modular P2P Transport Refresh (2026)](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)

## Goal

Define the multipath scheduling, `PATH_STATUS_BACKUP`, and `PATH_ABANDON` hygiene policy for `id` and `Fleet` endpoints running `iroh 1.4.2+` / `noq`.

## Proposed Policy & Checks

1. **Backup vs. Active Path Discipline**: Mark relay and metered cellular paths `PATH_STATUS_BACKUP` while keeping direct LAN/Wi-Fi paths `PATH_STATUS_AVAILABLE` to prevent high-RTT relay packets from stalling stream reassembly.
2. **Strict `PATH_ABANDON` Cleanup**: Explicitly abandon failed or churned mobile interface paths so peers reclaim `MAX_PATH_ID` budgets without hitting `PATHS_BLOCKED`.
3. **Multipath `qlog` Capture**: Enable `draft-huitema-quic-qlog-multipath` traces in staging mobile handoff tests (Wi-Fi ↔ 5G ↔ relay fallback).
