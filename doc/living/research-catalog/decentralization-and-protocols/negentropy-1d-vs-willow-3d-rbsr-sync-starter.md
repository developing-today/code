# Negentropy 1D vs. Willow 3D Range-Based Set Reconciliation for `id` Blob & Event Sync

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Negentropy & NIP-77: 1D Range-Based Set Reconciliation](./negentropy-rbsr-set-reconciliation-nip77-rust-2026.md)
  - [Willow Protocol & Meadowcap Final Spec (3D RBSR)](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)

## Scope & Research Questions

1. Benchmark 1D Negentropy RBSR (`(timestamp, blake3_id)`) against Willow 3D RBSR (`(subspace, path, timestamp)`) across `10K`–`1M` document manifests with `0.1%`, `1%`, and `10%` symmetric differences.
2. Compare SQLite B-tree / Durable Object SQLite indexing cost for maintaining Negentropy range fingerprints vs. Willow 3D monoid summaries.
3. Determine where 1D Negentropy suffices for `id` blob sync vs. where Willow's multi-dimensional capability-scoped ranges are worth the extra complexity.

## Initial Takeaways & Gaps

- **Takeaway**: Negentropy achieves $O(d \log n)$ reconciliation with a fraction of the indexing complexity of 3D RBSR, making it ideal for flat timestamped catalogs; Willow wins when peers need partial prefix/subspace sync.
- **Gap**: Needs `r2` Rust/SQLite benchmark measuring RTT count, bytes transferred, and fingerprint computation time.
