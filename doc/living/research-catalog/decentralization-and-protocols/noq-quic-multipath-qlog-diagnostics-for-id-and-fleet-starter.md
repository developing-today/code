# noq QUIC Multipath & QLog Diagnostics for id & Fleet (Starter Draft)

- **Slug**: `noq-quic-multipath-qlog-diagnostics-for-id-and-fleet-starter`
- **Category**: P2P Transport Observability & Diagnostics
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [noq (QUIC Multipath & NAT Traversal) & iroh-blobs Modular P2P Transport (Late 2026 Refresh)](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Instrument `id` and `fleet` Iroh endpoints with `noq` multipath observability:

1. **Opt-In QLog Capture**: Emit `noq` multipath QLog traces on demand to inspect relay-to-direct transitions and congestion behavior in `qvis`.
2. **Single-Router ALPN Multiplexing**: Share one `Endpoint` + `Router` across `iroh-blobs` and `id` RPC ALPNs to amortize hole-punching and keep relay fallback warm.
