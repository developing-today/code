# DragonflyDB (`v2.1`, 2025–Dec 2026): Shared-Nothing `io_uring`, `IoLoopV2`, DSAL License Change & Redbus Benchmarks vs. Valkey

- **Slug**: `dragonflydb-v21-2025-2026`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b049` (`research-library-lane4-b049-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [DragonflyDB `v2.1` (DSAL) vs. Valkey `9.2.2` (BSD Forkless) for `id`, `fleet` & Homelab](./dragonflydb-v21-dsal-vs-valkey-922-bsd-forkless-for-id-fleet-and-homelab-2026.md)
  - [Valkey (`8.1`–`9.2.2`, 2025–Dec 2026) Deep Dive](./valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026.md)

## 1. Executive Summary & Late-2026 License Shift

**DragonflyDB** (`dragonflydb/dragonfly`) is a modern C++ Redis- and Memcached-compatible in-memory datastore built on a **shared-nothing, thread-per-core** architecture using Linux `io_uring`, user-space fibers, a cache-friendly **Dash** hashtable, and forkless snapshots ([DragonflyDB Releases](https://github.com/dragonflydb/dragonfly/releases), [AurigaIT DragonflyDB Overview](https://aurigait.com/blog/dragonflydb-vs-redis/)).

In late 2026 (`v2.1`, Dec 2026), Dragonfly shipped two major developments:

1. **License Change (`#8739`)**: Changed from **BSL 1.1** to **DSAL** (Dragonfly Source Available License) starting with `v2.1` — moving further away from OSI-approved open source at the exact moment BSD-licensed **Valkey `9.2`** closed the forkless-snapshot and memory-efficiency gap ([DragonflyDB Releases](https://github.com/dragonflydb/dragonfly/releases)).
2. **Engine Upgrades**: Enabled the new **RESP `IoLoopV2`** by default (`#8576`), added `FT.ALIAS*` / multi-attribute search queries (`#8556`, `#8649`, `#8604`), AVX2/NEON kernels, and upstream `CVE-2025-32023` fixes.

## 2. Benchmarks: Independent Redbus Evaluation (Apr 2026) vs. Vendor Claims

- **Vendor / Headline Claim**: Up to **3.8M QPS** on a single AWS `c6gn.16xlarge` node (~25x single-threaded Redis) with 30–80% lower RAM ([AurigaIT](https://aurigait.com/blog/dragonflydb-vs-redis/)).
- **Independent Production Evaluation (Redbus Engineering, Apr 3, 2026)** comparing DragonflyDB vs. Valkey and Redis ([Redbus DragonflyDB Evaluation](https://medium.com/redbus-in/redbus-journey-dragonflydb-evaluation-adoption-2025-2026-a06ac0ea4d24)):

| Workload                                | Dragonfly vs. Valkey Throughput / RAM                        | Critical Nuance / Where Valkey Won                                                               |
| :-------------------------------------- | :----------------------------------------------------------- | :----------------------------------------------------------------------------------------------- |
| **String `SET` / `GET`**                | +64% `SET` / +44% `GET` ops/s; -29% RAM; -76% snapshot size  | Valkey won **p99.9 latency** by 7% (`SET`) and 16% (`GET`)                                       |
| **Sorted Set `ZADD` / `ZRANGEBYSCORE`** | +61% `ZADD` / +30% `ZRANGEBYSCORE` ops/s; -45–50% RAM        | Valkey won `ZADD` **p99 by 97%** and **p99.9 by ~645%**                                          |
| **Hash `HSET` / `HMGET`**               | +95.3% `HSET` ops/s; -8% RAM; -83% snapshot size & -94% time | Dragonfly +3–14% CPU                                                                             |
| **List `LPUSH` / `LRANGE`**             | +31% `LPUSH` ops/s                                           | Valkey won `LRANGE` (+23% ops/s); Dragonfly snapshot was **~1,862% larger** & **~2,937% slower** |
| **Set `SADD` / `SISMEMBER`**            | +26% `SADD` / +13% `SISMEMBER`; -7–12% RAM                   | Valkey won `SADD` p99 by 17% & snapshot time by 47–51%                                           |

_(Note: Redbus tested prior to Valkey `9.2`'s Nov 2026 B+ tree sorted sets and forkless `BGSAVE`, which narrow Dragonfly's sorted-set RAM and snapshot lead further.)_

## 3. Failure Modes & Compatibility Gaps

1. **Non-OSI DSAL Licensing (`v2.1+`)**: Incompatible with strict FOSS/OSI policies and managed-service redistribution without commercial licensing.
2. **Command & Eviction Parity Gaps**: Reports document missing/partial support for cluster-specific commands (e.g., `CLUSTER ADDSLOTS`, Lua `redis.call("CLUSTER", "nodes")`), narrower `maxmemory-policy` options (`allkeys-lru` / `volatile-lru` vs. Redis/Valkey's 8 policies), and edge-case commands (`GEOSEARCH`/`BITFIELD`) requiring canary validation before migration ([LibHunt 2026 Roundup](https://www.libhunt.com/compare-dragonfly-vs-amzn-drivers)).
3. **Heavy-List Snapshot Inflation & p99.9 Spikes**: Redbus observed extreme LIST snapshot bloat (~18.6x larger) and unexplained `ZADD` p99.9 spikes compared to Valkey.

## 4. Concrete Relevance to `developing-today/code`

- **Default to Valkey `9.2.2` (BSD-3-Clause)**: For `id`, `fleet`, `launchpad`, and Threadripper homelab nodes, Valkey `9.2.2` now delivers forkless `BGSAVE`, compressed replication, B+ tree sorted sets, and ACL Roles under a permanent BSD license without DSAL legal friction or LIST-snapshot surprises. Consider DragonflyDB only for a specialized self-hosted single-node >250k QPS cache where vertical multi-core scaling beats running a Valkey cluster.

## 5. Primary Citations

- [`dragonflydb/dragonfly` GitHub Releases (`v2.1` DSAL `#8739`, `IoLoopV2` `#8576`)](https://github.com/dragonflydb/dragonfly/releases)
- [Redbus Engineering — DragonflyDB Evaluation & Adoption (Apr 3, 2026)](https://medium.com/redbus-in/redbus-journey-dragonflydb-evaluation-adoption-2025-2026-a06ac0ea4d24)
- [AurigaIT — DragonflyDB vs. Redis & Valkey (Updated May 2026)](https://aurigait.com/blog/dragonflydb-vs-redis/)
- [LibHunt — Dragonfly 2026 Compatibility & Snapshot Roundup](https://www.libhunt.com/compare-dragonfly-vs-amzn-drivers)
