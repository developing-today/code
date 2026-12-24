# QUIC GSO/GRO, ECN & Multipath Tuning in Rust (`quinn-udp`, `quinn-proto`, `iroh`)

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Quinn (`quinn 0.11.12` & `quinn-proto 0.11.19`): Sans-I/O Rust QUIC & 2026 CVEs](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)

## Scope & Research Questions

1. Audit Linux/Talos/Android kernel UDP buffer limits (`net.core.rmem_max`/`wmem_max`), UDP GSO/GRO batching, and ECN fallback behavior in `quinn-udp` and `iroh`.
2. Measure throughput and tail-latency impact of `aws-lc-rs` vs. `ring` crypto providers and `qlog` tracing overhead under `id` blob transfers.
3. Track upstream `quinn` Multipath QUIC (`#224`) convergence with `iroh`'s relay-to-direct path migration.

## Initial Takeaways & Gaps

- **Takeaway**: Default Linux UDP socket buffer limits often bottleneck QUIC throughput far before CPU/crypto saturation; tuning `rmem_max`/`wmem_max` and verifying GSO/ECN fallback yields immediate wins.
- **Gap**: Needs `r2` Talos Linux & Android carrier-NAT benchmark matrix.
