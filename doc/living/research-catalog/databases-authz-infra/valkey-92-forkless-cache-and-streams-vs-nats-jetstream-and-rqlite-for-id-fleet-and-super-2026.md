# Valkey 9.2 Forkless Cache & Streams vs. NATS JetStream and rqlite for `id`, `fleet` & `super`

- **Slug**: `valkey-92-vs-nats-jetstream-rqlite-starter`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b048` (`research-library-lane4-b048-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Valkey (`8.1`–`9.2.2`, 2025–Dec 2026) Deep Dive](./valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026.md)
  - [rqlite (`v9`–`v10.10.2`, 2025–2026) Deep Dive](./rqlite-v9-to-v10-10-2-2025-2026-raft-replicated-sqlite-cdc-non-blocking-snapshots-deterministic-seeding-and-security-hardening-2026.md)
  - [rqlite `v10.10.2` vs. Turso MVCC & etcd](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md)

## Decision Framing

For `id`, `fleet`, and `super`, ephemeral hot state (rate limits, short-lived sessions, response caches) is often conflated with durable messaging or small-scale consensus state. Valkey `9.2.2`'s forkless snapshots, `INCREX`, `XACKDEL`, and modular Lua removal make it far cheaper to run safely on Talos homelab nodes, but it does **not** replace Raft consensus or JetStream's durable subject routing.

| Dimension                 | Valkey `9.2.2`                                                            | NATS JetStream                                                 | `rqlite v10.10.2`                                     |
| :------------------------ | :------------------------------------------------------------------------ | :------------------------------------------------------------- | :---------------------------------------------------- |
| **Primary Role**          | Sub-ms volatile/semi-durable KV, rate limits (`INCREX`), hot sorted sets  | Durable pub/sub, work queues, KV/Object over subject hierarchy | Linearizable Raft-replicated SQLite control state     |
| **Consistency Model**     | Async replication (potential data loss on failover)                       | Raft per stream/bucket (R3/R5)                                 | Raft SQLite (strong/linearizable reads)               |
| **Memory Footprint**      | In-memory dataset; forkless `BGSAVE` removes 2x CoW spike                 | Disk- or memory-backed streams; modest baseline                | Full SQLite DB in memory/disk; tiny cluster footprint |
| **Best Fit in Our Stack** | `id` rate-limit buckets, `launchpad` edge/API hot cache, `super` presence | Cross-service event bus, decoupled async workers               | `fleet` metadata, small HA control-plane tables       |

## Open Questions for Follow-Up (`r2` Promotion)

1. Measure `Valkey 9.2.2` forkless `BGSAVE` p99 latency impact under 50k ops/s write load on Threadripper homelab nodes vs. classic `fork()` CoW.
2. Track the official Valkey Kubernetes Operator `1.0` release (targeted Jan 2027) for automated Talos cluster-mode deployments with `cert-manager` mTLS.
