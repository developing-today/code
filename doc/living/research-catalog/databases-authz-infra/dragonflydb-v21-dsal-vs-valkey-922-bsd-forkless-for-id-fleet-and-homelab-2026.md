# DragonflyDB `v2.1` (DSAL) vs. Valkey `9.2.2` (BSD Forkless) for `id`, `fleet` & Homelab

- **Slug**: `dragonflydb-v21-vs-valkey-922-starter`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b049` (`research-library-lane4-b049-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [DragonflyDB (`v2.1`, 2025–Dec 2026) Deep Dive](./dragonflydb-v21-2025-2026-shared-nothing-io-uring-dsal-license-change-and-redbus-benchmarks-vs-valkey-2026.md)
  - [Valkey (`8.1`–`9.2.2`, 2025–Dec 2026) Deep Dive](./valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026.md)

## Head-to-Head Summary (Dec 2026)

| Dimension                 | Valkey `9.2.2`                                                           | DragonflyDB `v2.1`                                                   |
| :------------------------ | :----------------------------------------------------------------------- | :------------------------------------------------------------------- |
| **License**               | BSD-3-Clause (Linux Foundation)                                          | DSAL (Source-Available, changed from BSL 1.1 in `v2.1`)              |
| **Snapshotting**          | Forkless `BGSAVE` + LZ4/Zstd compression                                 | Forkless `io_uring` snapshots (watch LIST snapshot bloat)            |
| **Scaling Model**         | Single-thread core + I/O threads; mature Cluster + atomic slot migration | Shared-nothing thread-per-core vertical scaling (>1M QPS/node)       |
| **Tail Latency & Parity** | Stronger p99.9 on `ZADD`/`SET`/`GET`; 100% RESP/Lua/eviction parity      | Higher avg throughput; narrower eviction policies & cluster Lua gaps |
| **Recommendation**        | **Default choice** for `id`, `fleet`, `launchpad` & homelab              | Niche single-node ultra-high-QPS cache only                          |
