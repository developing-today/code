# Starter: Microsoft Garnet Hybrid Memory+SSD Cache-Store Evaluation (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `databases-authz-infra` (Lane 4, Batch 050)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [Microsoft Garnet (`2025`–`2026`) Deep Dive](./microsoft-garnet-2025-2026-tsavorite-rumds-epsm-native-linux-storage-and-mit-cache-store-vs-valkey-dragonfly-2026.md)

## When to Use This Pattern

Evaluate **Microsoft Garnet** (MIT license) when a RESP-compatible cache workload needs **RAM + NVMe/SSD tiering** (datasets larger than DRAM), high-concurrency TLS throughput, or multi-threaded C# server-side extensions — without adopting DragonflyDB's source-available DSAL ([DragonflyDB v2.1](./dragonflydb-v21-2025-2026-shared-nothing-io-uring-dsal-license-change-and-redbus-benchmarks-vs-valkey-2026.md)).

## Evaluation & Cutover Checklist

1. **Command-Matrix Audit First**: Record every RESP command your application and client SDKs issue (including Lua scripts, streams, pub/sub, or Redis modules) and verify support in Garnet before benchmarking.
2. **Runtime & Storage Selection**: Run on Linux with `.NET 8.0` / `.NET 10.0` and test Tsavorite's native Linux storage backend against fast local NVMe for hybrid-log spillback.
3. **Workload-Matched Benchmarking**: Test both pipelined/high-concurrency throughput (where Garnet's shared-nothing sessions + Tsavorite shine) and single-client p99 latency under memory pressure (when reads spill from RAM to SSD) against [Valkey `9.2.2`](./valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026.md).
4. **Durability & Failover Drill**: Enable DOL checkpointing/AOF + cluster replication and verify failover time and ETag optimistic-concurrency behavior if using HTTP-aligned cache validation.

## Verification Gates

- Zero unsupported-command errors under 100% mirrored production/staging traffic.
- Measured RAM + NVMe p99 latency stays within SLO under target working-set spill ratio.
