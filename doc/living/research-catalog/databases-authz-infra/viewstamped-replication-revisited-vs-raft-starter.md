# Viewstamped Replication Revisited (VRR) vs. Raft & Paxos for Deterministic Storage Engines

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [TigerBeetle (0.17–0.18.1): VRR, VOPR DST & Zig OLTP](./tigerbeetle-vrr-vopr-dst-zig-oltp-2026.md)

## Scope & Research Questions

1. Compare Viewstamped Replication Revisited (Liskov & Cowling, 2012) and TigerBeetle's VSR extensions against Raft (CockroachDB/TiKV/etcd) and Multi-Paxos (Spanner/FoundationDB) across leader election, view-change latency, and storage-fault recovery.
2. Evaluate how VSR's deterministic view-number primary rotation (`view % replicas`) eliminates randomized election timeouts and simplifies Deterministic Simulation Testing (DST).
3. Assess whether a minimal Rust or Zig VRR state machine is practical for small `Fleet` metadata/coordination services vs. adopting existing Raft (`openraft`) or FoundationDB/TigerBeetle.

## Initial Takeaways & Gaps

- **Takeaway**: VRR predates Raft and naturally separates normal-case replication, view change, and disk-corrupting recovery—making it well suited to strict storage fault models where a replica can lose its local WAL and safely rejoin via state sync.
- **Gap**: Needs `r2` comparison of formal TLA+/Quint specs, reconfiguration protocols, and tail-latency behavior under asymmetric gray failures.
