# TigerBeetle (0.17–0.18.1, 2025–2026): Viewstamped Replication Revisited, Strict Storage Fault Tolerance, VOPR DST, and Zero-Dependency Rust Clients

- **Status**: `r2` (Deep Research)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Viewstamped Replication Revisited (VRR) vs. Raft & Paxos (Starter)](./viewstamped-replication-revisited-vs-raft-starter.md)
  - [FoundationDB 7.3–8.0 DST & Sharded RocksDB](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md)

## 1. Executive Summary & Scope

TigerBeetle is an open-source (Apache 2.0, no CLAs), distributed financial/OLTP accounting database written in Zig that co-designs its consensus protocol (Viewstamped Replication Revisited, VSR/VRR), LSM-forest storage engine, and direct I/O execution loop around a fixed double-entry ledger schema (`Account` and `Transfer` records) with strict serializability. By December 2026 (`0.18.0` and `0.18.1`), TigerBeetle has shipped an official zero-dependency Rust client (`cargo add tigerbeetle@=0.18.1`) with reusable zero-allocation buffer APIs, transitioned Linux clients from `io_uring` to `epoll` while keeping server replicas on `io_uring`/Direct I/O, launched TigerBeetle Managed Cloud (August 2026), and survived an independent 2025 Jepsen audit including helical bit-flip storage corruption.

## 2. Architecture & Design Mechanics

- **Co-Designed Consensus & Storage (VSR + LSM Forest)**: Rather than layering a general-purpose SQL engine atop an external Raft library and POSIX buffered I/O, TigerBeetle couples a 6-replica Viewstamped Replication (VSR) state machine directly to an `O_DIRECT` + `io_uring` (Linux) grid storage engine and LSM-forest. Every transaction batch (up to `8,189` events per request) is synchronously replicated to a `3/6` commit quorum and asynchronously repaired/replicated across all `6/6` replicas.
- **Strict Storage Fault Model & AEGIS Checksums**: TigerBeetle explicitly models process crashes, network partitions, clock skew, silent bit-flips, misdirected I/O, and `fsync` failures (fsyncgate). Every block and WAL header is protected by out-of-band 128-bit AEGIS checksums; corrupted sectors are repaired from healthy peers rather than crashing the cluster or propagating silent corruption. In `0.18.0` (`eea587c`), keeping additional AEGIS state in CPU registers yielded a ~4% end-to-end throughput gain.
- **Static Allocation & TigerStyle**: Replicas allocate all memory up front at startup (no runtime heap allocation after init, eliminating GC pauses and OOM fragmentation) and enforce aggressive invariant assertions paired with `constants.verify`. In `0.17.9` (`#3852`), an experimental `--memory` CLI flag was added to auto-size grid and object caches to assigned container/host RAM.
- **LSM Compaction & Tail-Latency Engineering**:
  - `0.17.6` (`#3673`, `#3770`): Switched compaction merge from a single large merge at the end of a bar to incremental compaction, substantially lowering tail latency.
  - `0.18.0` (`797f5f5`, `7bcca04`): Bypassed the block cache for compaction-only value reads (~5% throughput gain) and deferred Level 0 LSM table coalescing until Level 0 fills, reducing write amplification.
- **Deterministic Simulation Testing (VOPR) + Vörtex**: TigerBeetle's VOPR simulator accelerates cluster time ~700x across a 256-core fleet, injecting partitions, asymmetric packet loss, clock skew, and helical disk corruption into production code. In 2025, the team added **Vörtex**, an intentionally non-deterministic real-process testing harness, to catch OS/kernel/client-driver integration bugs that deterministic mocks cannot model.

## 3. History & 2025–2026 Evolution

- **2020–2024**: Project initiated (2020) and company founded (2022) by Joran Dirk Greef; reached `0.16.x` with VSR view-change hardening, two-phase pending transfers, and CDC foundations.
- **June 2025 — Independent Jepsen Audit**: Jepsen tested `0.16.11`–`0.16.30`, confirming exceptional resilience under helical bit-flip disk corruption while finding crashes and query-engine correctness issues—all fixed by `0.16.45` except TigerBeetle's deliberate choice of indefinite client retries.
- **2025–Mid 2026 (`0.17.0`–`0.17.9`)**:
  - `0.17.0`: Replaced sparse error-only `create_accounts`/`create_transfers` results with dense timestamped results for every event, and enforced client-side `AccountFilter.limit`/`QueryFilter.limit` bounds (`too_much_data`).
  - `0.17.5`–`0.17.7` (May–Jun 2026): Added Ruby client, Linux `DISCARD` on block device format (`#3592`), and incremental compaction (`#3673`); introduced a pending-transfer schema upgrade bug (`#3808`) that was fixed in `0.17.8` (Jun 22, 2026).
  - `0.17.9` (Jul 6, 2026): Added online schema validation (`#3840`), experimental `--memory` flag (`#3852`), and Rust client improvements.
- **August 2026**: Launched **TigerBeetle Managed Cloud** (Startup plan: $2,048/month per cluster billed annually, covering 256M stored accounts/transfers and 8M lookups/queries/month).
- **December 2026 (`0.18.0` & `0.18.1`)**:
  - Published the official **Rust client** (`cargo add tigerbeetle@=0.18.1`) with zero external dependencies (`339bff5` removed `futures`) and `*_reusable` buffer-passing APIs (`create_transfers_reusable`).
  - Switched Linux **clients** from `io_uring` to `epoll` (using `CLOCK_BOOTTIME` in `f2cf0e0` so VM suspension does not break timeouts; `0.18.1` fixed a small-OS-TCP-buffer registration bug `32fcf72`) while unifying `stdx.IO` at compile-time (`73b0700`).
  - Fixed a subtle correctness interaction (`90f13b8`) where simultaneous `import` + `CDC` + timed pending-transfer expiry could cause CDC to miss events or imported transfers to mutate expired balances.

## 4. Design Trade-Offs & Failure Modes

| Dimension                      | Strength                                                                                  | Trade-Off / Failure Mode                                                                                                                |
| :----------------------------- | :---------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------- |
| **Fixed Double-Entry Schema**  | Eliminates lock-manager/SQL-planner overhead; guarantees conservation of balances         | Cannot store arbitrary strings, JSON metadata, or ad-hoc relational joins; requires a companion OLGP DB (e.g., PostgreSQL/SQLite)       |
| **Indefinite Client Retries**  | Prevents callers from mishandling ambiguous network timeouts (`indefinite failure`)       | Callers must enforce their own outer deadline/circuit-breaker; Jepsen explicitly criticized lack of first-class timeout errors          |
| **Strict Upgrade Matrix**      | Explicit wire compatibility (`0.18.1` supports clients `>= 0.16.4`, replicas `>= 0.17.7`) | Clients **cannot** be newer than cluster replicas; schema-change bugs (like `0.17.5`–`0.17.7` `#3808`) require careful rolling upgrades |
| **Linux Client `epoll` Shift** | Avoids container seccomp/Docker `io_uring` restrictions in client apps                    | `0.18.0` had an initial `epoll` TCP-buffer registration regression fixed in `0.18.1`; server replicas still require `io_uring` on Linux |
| **Single-Cluster Scale**       | Predictable sub-100ms tail latency under 90% hot-account contention                       | Not a horizontally auto-sharded multi-petabyte SQL store; multi-cluster sharding must be partitioned at the application layer           |

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources)**:
  - Release `0.18.1` (Dec 2026) supports clients `>= 0.16.4` and upgrades from replicas `>= 0.17.7`, ships a zero-dependency Rust crate (`tigerbeetle@=0.18.1`), and moves Linux clients to `epoll` ([GitHub Releases](https://github.com/tigerbeetle/tigerbeetle/releases)).
  - `0.18.0` commits document ~5% throughput gain from compaction cache bypass (`797f5f5`) and ~4% end-to-end gain from register-resident AEGIS (`eea587c`).
  - Independent Jepsen 2025 testing (`0.16.11`–`0.16.30`) verified helical disk-corruption resilience and reported query-engine/crash issues addressed by `0.16.45` ([Dominik Tornow / Jepsen summary](https://dtornow.substack.com/p/jepsen-and-tigerbeetle), [TigerBeetle 2025 Yearbook](https://tigerbeetle.com/newsletters/2025-12-17-2025-in-tigerland)).
- **Vendor Claims (Requires Independent Workload Validation)**:
  - Homepage headline claims of `250K–750K TPS`, `75ms P100 latency`, `90% contention`, `1T+ transactions`, and `600K+ TPS` NYSE race records ([TigerBeetle.com](https://tigerbeetle.com/)) reflect batched canonical workloads (`8,189` transfers/batch) on tuned NVMe hardware, not unbatched single-transfer RPC latency over WAN.
  - Managed Cloud pricing ($2,048/mo Startup tier) reported via press coverage ([MoneyMakers](https://www.moneymakers.com/articles/news/tigerbeetle-specialist-ledger-managed-cloud)); verify current tiers directly before budgeting.
- **Speculation / Open Questions**:
  - Whether TigerBeetle will add native multi-cluster transparent sharding or SQL/Wasm stored procedures remains unconfirmed and contrary to its current minimalism.

## 6. Cross-Platform, Wasm & Android Implications

- **Server Replicas**: Production-supported on Linux (`x86_64`/`aarch64`) with `io_uring` and `O_DIRECT`. Not intended to run as a browser/Wasm or Android on-device database.
- **Clients & Edge/Mobile**: The `0.18.0` Linux `epoll` switch removes a major seccomp friction point for running TigerBeetle clients inside locked-down Kubernetes/Talos pods and Nix-built Rust services. Because clients speak a custom TCP binary protocol with persistent sessions, Cloudflare Workers (HTTP/WebSocket-oriented) and Android apps should front TigerBeetle behind a Rust/Go API gateway or batching proxy rather than connecting directly from untrusted edge/mobile clients.

## 7. Relevance to `developing-today/code` (`id`, `Super`, `Fleet`, `Launchpad`, `Roc`)

- **High-Contention Quota, Credit & Usage Ledgers (`Super`, `Launchpad`, `id`)**: Rather than burning PostgreSQL row locks on hot credit/rate-limit/quota counters, `Super` or `Launchpad` can offload strict double-entry quota accounting to a self-hosted 3-node or 6-node TigerBeetle cluster on Talos Linux while keeping user/document metadata in PostgreSQL/SQLite.
- **Zero-Dependency Rust Integration**: The new `0.18.1` zero-dependency Rust client (`*_reusable` buffer APIs) fits `developing-today/code`'s lean Rust crate hygiene cleanly without pulling `futures` or heavy async runtimes.
- **Engineering Pattern Adoption (`Fleet` / `id` DST)**: Even without deploying TigerBeetle as a database, its VOPR + Vörtex dual testing pattern (deterministic simulation + non-deterministic real-process fault injection) and `CLOCK_BOOTTIME` timeout discipline are directly applicable to `Fleet` consensus/watchdog services.

## 8. Primary Citations

1. [TigerBeetle GitHub Releases (`0.17.5`–`0.18.1`)](https://github.com/tigerbeetle/tigerbeetle/releases)
2. [TigerBeetle Official Site & Architecture Claims](https://tigerbeetle.com/)
3. [TigerBeetle API Changes Documentation (`0.16.x`–`0.17.0`)](https://docs.tigerbeetle.com/coding/api-changes/)
4. [2025 in TigerLand — Vörtex, Jepsen, CDC & Multi-Batching](https://tigerbeetle.com/newsletters/2025-12-17-2025-in-tigerland)
5. [Jepsen & TigerBeetle Analysis (Dominik Tornow, July 2025)](https://dtornow.substack.com/p/jepsen-and-tigerbeetle)
6. [TigerBeetle Specialist Ledger & Managed Cloud Overview (Nov 2026)](https://www.moneymakers.com/articles/news/tigerbeetle-specialist-ledger-managed-cloud)
