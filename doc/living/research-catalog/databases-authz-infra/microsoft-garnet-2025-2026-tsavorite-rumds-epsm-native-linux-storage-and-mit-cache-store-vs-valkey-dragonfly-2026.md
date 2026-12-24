# Microsoft Garnet (`2025`–`2026`): Tsavorite RUMDS, EPSM Concurrency, Native Linux Storage Backend, and MIT Cache-Store Tradeoffs vs. Valkey & DragonflyDB

- **Tier**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4, Batch 050)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Related Starter (`r1`)**: [Microsoft Garnet Hybrid Memory+SSD Cache-Store Evaluation](./starter-microsoft-garnet-hybrid-memory-ssd-cache-store-evaluation-2026.md)
- **Related Catalog Entries**:
  - [Valkey 8.1 to 9.2.2 Deep Dive](./valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026.md)
  - [DragonflyDB v2.1 Shared-Nothing, io_uring, DSAL License Change, and Benchmarks vs. Valkey](./dragonflydb-v21-2025-2026-shared-nothing-io-uring-dsal-license-change-and-redbus-benchmarks-vs-valkey-2026.md)

## Executive Summary

**Microsoft Garnet** is an **MIT-licensed**, RESP-compatible remote cache-store from Microsoft Research built on **.NET** (`net8.0` / `net10.0`) and the **Tsavorite** hybrid-log storage engine ([Garnet PVLDB 2025 Paper](https://badrish.net/papers/garnet-vldb2026.pdf); [Aerospike Redis Alternatives 2027](https://aerospike.com/blog/redis-alternatives-which-fits-your-stack/)). Unlike Valkey (in-memory C with forkless BGSAVE/replication) and DragonflyDB (shared-nothing C++ on `io_uring` under the source-available DSAL), Garnet combines **shared-nothing per-session networking** over a **latch-free shared-everything Tsavorite store** with native **RAM + SSD / Azure Storage tiering** and C# server-side extensibility. Across 2026, Garnet's engineering focus has expanded Linux production readiness — including a **native Linux storage backend in Tsavorite** ([PR #1831](https://github.com/microsoft/garnet/actions/runs/26553147006/job/78219849735?pr=1831)), **`.NET 10.0`** CI/runtime targeting, and **ETag command/object support** ([GitHub Actions ETag Run](https://github.com/microsoft/garnet/actions/runs/23071510721)).

## Architecture: Tsavorite, RUMDS, EPSM, and DOL

The peer-reviewed PVLDB paper (_Chandramouli, Zois, et al., PVLDB 19(2): 224–237, 2025_, [PDF](https://badrish.net/papers/garnet-vldb2026.pdf)) documents four architectural pillars that distinguish Garnet from traditional Redis forks:

1. **Shared-Nothing Sessions over Shared-Everything Store**:
   - Garnet corrals all concurrency inside Tsavorite: multiple shared-nothing Garnet/Tsavorite sessions operate concurrently on a single shared-everything data store (hash index, in-memory hybrid log, and tiered SSD/cloud storage) per node.
   - Upper layers (TLS termination, RESP parsing, packet batching) remain thread-safe and task-parallel by construction with session isolation and no global lock.
2. **The RUMDS Storage Interface**:
   - Tsavorite exposes five latch-free primitives — **`Read`, `Upsert`, `Modify`, `Delete`, `Scan`** — paired with user-supplied callbacks (`Reader`, `InitialWriter`, `SingleWriter`, `InitialUpdater`, `GetLength`).
   - Hundreds of RESP commands (e.g., `GET`, `GETRANGE`, `TTL`, `SETXX`, `INCRBY`) map cleanly onto RUMDS, and applications can write custom transactional/compound server-side extensions directly in C# without Lua's single-threaded bottleneck.
3. **EPSM (Epoch-Protected State Machine)**:
   - Garnet uses EPSMs as a uniform, non-blocking control-plane mechanism for checkpoints, cluster topology transitions, and memory/log epoch advancement without stop-the-world pauses.
4. **DOL (Durability Operation Log) & Hybrid Tiering**:
   - A single DOL serves both standalone AOF-style durability and cluster secondary replication, while Tsavorite's hybrid log spills cold records transparently from RAM to local NVMe/SSD or Azure Storage — allowing datasets larger than RAM on a single node.

## 2025–2026 Engineering Progress & Benchmarks

- **Published Performance Envelope**: In the [PVLDB 2025 paper](https://badrish.net/papers/garnet-vldb2026.pdf), Microsoft Research reports up to **100× higher throughput** and **4× lower end-to-end latency** than comparable cache-stores under high-concurrency batched workloads (note: lab benchmarks favor high-core-count servers and pipelined/batched clients; always re-benchmark single-client unbatched latency on your target workload).
- **Linux Storage & .NET 10 Maturity (2026)**: Historically Windows/Azure-first, Garnet's 2026 `main` branch adds a **native Linux storage backend for Tsavorite** ([PR #1831](https://github.com/microsoft/garnet/actions/runs/26553147006/job/78219849735?pr=1831)), tests continuously on `ubuntu-latest` across both `net8.0` and `net10.0`, and introduces **ETag command syntax + ETag object support** for optimistic concurrency / HTTP-aligned cache validation ([GitHub Actions ETag Run](https://github.com/microsoft/garnet/actions/runs/23071510721)).

## Comparison: Garnet vs. Valkey `9.2.2` vs. DragonflyDB `v2.1`

| Dimension                   | Microsoft Garnet (`2025`–`2026`)                                                 | Valkey (`8.1`–`9.2.2`)                                                      | DragonflyDB (`v2.1`)                                              |
| :-------------------------- | :------------------------------------------------------------------------------- | :-------------------------------------------------------------------------- | :---------------------------------------------------------------- |
| **License**                 | **MIT** (fully permissive OSI)                                                   | **BSD-3-Clause** (Linux Foundation)                                         | **DSAL** (source-available, commercial cloud restrictions)        |
| **Runtime & Engine**        | .NET (`net8.0`/`net10.0`) + Tsavorite hybrid log (RUMDS/EPSM)                    | C, multi-threaded I/O + forkless BGSAVE                                     | C++20, shared-nothing per-core + `io_uring`                       |
| **Larger-than-RAM Tiering** | **Native** (RAM → local SSD/NVMe → Azure Storage)                                | RAM-bound (no built-in SSD tiering)                                         | RAM-primary (experimental/tiering secondary to memory density)    |
| **Server-Side Extensions**  | **C# custom commands / transactions** (multi-threaded)                           | Lua / Valkey Functions / C modules                                          | Lua (single-shard or locked cross-shard)                          |
| **RESP Command Coverage**   | **Partial** (core strings/objects/cluster solid; verify exotic modules/commands) | **Near-100% Redis drop-in**                                                 | High Redis coverage, some module gaps                             |
| **Best Fit**                | High-throughput MIT cache with >RAM SSD tiering or .NET/C# shops                 | Default open-source drop-in for Redis workloads & OpenBao `database/valkey` | Maximum single-node in-memory throughput where DSAL is acceptable |

_Cross-reference: See [Valkey 8.1 to 9.2.2](./valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026.md) and [DragonflyDB v2.1](./dragonflydb-v21-2025-2026-shared-nothing-io-uring-dsal-license-change-and-redbus-benchmarks-vs-valkey-2026.md) for full single-engine deep dives._

## Decision Matrix & Caveats

- **Adopt Garnet when**: You need **MIT licensing** (no DSAL legal review), datasets exceed affordable DRAM (Tsavorite RAM+NVMe tiering), or high-concurrency TLS/pipelined workloads bottleneck single-threaded Redis instances.
- **Stick with Valkey when**: You rely on broad Redis module/command parity, minimal container memory overhead (no .NET GC/runtime footprint), or direct ecosystem integrations like OpenBao's `database/valkey` plugin.
- **Key Caveat**: Audit every RESP command your client libraries emit against Garnet's supported command matrix before cutover; partial command coverage remains the primary migration friction ([Aerospike Redis Alternatives 2027](https://aerospike.com/blog/redis-alternatives-which-fits-your-stack/)).

## Primary Sources

- [Garnet: A Next-Generation Cache-Store for Accelerating Applications and Services — PVLDB 19(2): 224–237 (2025)](https://badrish.net/papers/garnet-vldb2026.pdf)
- [Microsoft Garnet PR #1831 — Tsavorite Native Linux Storage Backend](https://github.com/microsoft/garnet/actions/runs/26553147006/job/78219849735?pr=1831)
- [Microsoft Garnet — New ETag Commands Syntax + ETag Object Support (`net10.0`)](https://github.com/microsoft/garnet/actions/runs/23071510721)
- [Aerospike — Redis Alternatives: Which Fits Your Stack (Oct 29, 2026)](https://aerospike.com/blog/redis-alternatives-which-fits-your-stack/)
