# Valkey (`8.1`–`9.2.2`, 2025–Dec 2026): Forkless `BGSAVE`, Compressed Replication, B+ Tree Sorted Sets, ACL Roles & Sentinel CVEs

- **Slug**: `valkey-81-to-922-2025-2026`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b048` (`research-library-lane4-b048-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Valkey 9.2 Forkless Cache & Streams vs. NATS JetStream and rqlite for `id`, `fleet` & `super`](./valkey-92-forkless-cache-and-streams-vs-nats-jetstream-and-rqlite-for-id-fleet-and-super-2026.md)
  - [rqlite (`v9`–`v10.10.2`, 2025–2026)](./rqlite-v9-to-v10-10-2-2025-2026-raft-replicated-sqlite-cdc-non-blocking-snapshots-deterministic-seeding-and-security-hardening-2026.md)
  - [ScyllaDB (`2026.2`) Tablets & Per-Tablet Raft](./scylladb-2026-2-tablets-per-tablet-raft-strong-consistency-and-source-available-licensing-2026.md)

## 1. Executive Summary & Evolution (2024–Dec 2026)

**Valkey** is the Linux Foundation–governed, BSD-3-Clause open-source fork of Redis `7.2.4` created in 2024 after Redis shifted `7.4` to dual RSALv2/SSPLv1 licensing (and later added AGPLv3 in Redis 8, May 2025) ([OSStend Valkey Production Guide](https://www.osstend.com/learn/valkey-guide), [Valkey.io](https://valkey.io/)). Across 2025 and 2026, Valkey moved well beyond drop-in parity into a distinct engineering roadmap:

| Release | Date       | Latest Patch (Dec 9, 2026) | Headline Architectural Changes                                                                                                                                                                                       |
| :------ | :--------- | :------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **8.1** | 2025-03-31 | `8.1.13`                   | Rewritten hashtable (~20 B less/KV without TTL, ~30 B less with TTL), 3.5x faster iterators, TLS negotiation offloaded to I/O threads, `logfmt`, `COMMANDLOG`, `SET IFEQ`                                            |
| **9.0** | 2025-10-21 | `9.0.9`                    | **Atomic slot migration** (whole slots transfer atomically rather than key-by-key), hash field expiration (`HEXPIRE`, `HGETEX`, `HSETEX`), numbered databases in cluster mode                                        |
| **9.1** | 2026-05-19 | `9.1.5`                    | Database-level ACLs, Lua split into an optional disableable module, certificate expiry in `INFO` + background TLS cert reload, up to 20% less RAM for `<128 B` strings                                               |
| **9.2** | 2026-11-19 | `9.2.2`                    | **Forkless `BGSAVE` & full sync**, **LZ4/Zstandard compressed replication & RDBs**, **B+ tree large sorted sets**, **ACL Roles**, **Space-Saving hot-key tracking**, Path Hash (`PH*`), `INCREX`, `XACKDEL`/`XDELEX` |

All active release lines (`7.2.17`, `8.0.14`, `8.1.13`, `9.0.9`, `9.1.5`, `9.2.2`) received an urgent **December 9, 2026** security release ([Valkey Releases](https://github.com/valkey-io/valkey/releases), [Valkey 9.2 Download](https://valkey.io/download/9.2/)).

## 2. Core Architecture & 9.2 Engineering Breakthroughs

### 2.1 Forkless Snapshots & Full Sync (`9.2`)

Historically, Redis/Valkey `BGSAVE` and diskless replica full sync relied on POSIX `fork()`, which triggers Linux Copy-on-Write (CoW) page duplication on every mutated 4 KiB page while the child process streams the snapshot. Under write-heavy workloads, operators had to leave 35–50% RAM headroom strictly for CoW spikes. Valkey `9.2` introduces **forkless save and full sync** (`rdb_last_bgsave_type:forkless` in `INFO persistence`), allowing snapshots and replica syncing without `fork()` CoW memory amplification ([Valkey 9.2 Release Blog](https://valkey.io/blog/valkey-9.2-release/), [Valkey.io](https://valkey.io/)).

### 2.2 Compressed Replication & RDB Snapshots (`9.2`)

Valkey `9.2` adds native **LZ4** and optional **Zstandard** (`BUILD_ZSTD=yes`) compression for both replication streams and RDB snapshots ([Valkey 9.2 Release Blog](https://valkey.io/blog/valkey-9.2-release/)). Paired with a new token-bucket client throttling framework that begins deferring replication-generating commands once the largest replica output buffer reaches 25% of its soft limit, cross-region and WAN replication becomes substantially more predictable.

### 2.3 B+ Tree Sorted Sets, Atomic Slot Migration & Cluster Multi-DB

- **B+ Tree Sorted Sets (`9.2`)**: Replaces skiplist-heavy overhead on large sorted sets with a compact B+ tree, delivering **36–43% less memory overhead per member** and up to **105% faster updates** on million-entry sets ([Valkey 9.2 Download](https://valkey.io/download/9.2/), [Linux Foundation Press Release](https://www.linuxfoundation.org/press/valkey-9.2-lowers-cost-of-ai-workloads-on-existing-infrastructure-alongside-new-distributed-kv-caching-capability)).
- **Atomic Slot Migration (`9.0`)**: Rebalancing after adding a shard transfers entire hash slots atomically while the source retains keys until completion, eliminating half-migrated slot edge cases (`CLUSTER MIGRATESLOTS`) ([OSStend Valkey Guide](https://www.osstend.com/learn/valkey-guide)).
- **Numbered Databases in Cluster Mode (`9.0`)**: Unlike Redis Cluster (which restricts clients to `db 0` and forbids `SELECT`), Valkey `9.0+` supports numbered databases inside cluster mode.

### 2.4 Security, ACL Roles & Post-Quantum TLS

- **ACL Roles (`9.2`)**: Reusable named permission policies applied to multiple users; edits to a role propagate immediately to every holder, and users can add permissions on top of a role (never restrict below it) ([Valkey 9.2 Release Blog](https://valkey.io/blog/valkey-9.2-release/)).
- **Modular Lua (`9.1`)**: Lua can be unloaded/disabled entirely for hardened deployments where server-side scripting is an unwanted attack surface.
- **Post-Quantum TLS 1.3**: Supported via hybrid PQ key exchange when built/run against OpenSSL `3.5+` with TLS 1.3 ([Valkey.io](https://valkey.io/)).

### 2.5 First-Party Modules, AI KV Caching & Kubernetes Operations

- **`valkey-bundle`**: Official container image bundling Valkey with `valkey-json`, `valkey-bloom`, `valkey-search`, and `valkey-ldap` ([`valkey-bundle` Releases](https://github.com/valkey-io/valkey-bundle/releases)).
- **Path Hash (`PH*`) & LMCache**: `9.2` introduces Path Hash for hierarchical prefix matching and distributed KV caching in LLM inference pipelines (first integrated with LMCache) ([Linux Foundation Press Release](https://www.linuxfoundation.org/press/valkey-9.2-lowers-cost-of-ai-workloads-on-existing-infrastructure-alongside-new-distributed-kv-caching-capability)).
- **Kubernetes Packaging**: The official Valkey Helm chart reached `1.0.0` on November 12, 2026 (supporting standalone, replicated, and 3-pod Sentinel modes on Valkey `9.0+`, **not** cluster mode); the official Valkey Kubernetes Operator targeted a December 2026 feature freeze and January 2027 `1.0` milestone ([OSStend Valkey Guide](https://www.osstend.com/learn/valkey-guide)).

## 3. Benchmarks: Verified Measurements vs. Vendor Claims

- **Verified / Published Engineering Benchmarks (Valkey Project)**:
  - **Compressed replication (`9.2`)**: On a 3-million JSON post cache, LZ4 halved the write stream sent to replicas (50–65% traffic reduction) and cut full-sync duration by ~35–36% at a CPU cost of ~2–4% of one core per replica ([Valkey.io](https://valkey.io/), [Linux Foundation Press Release](https://www.linuxfoundation.org/press/valkey-9.2-lowers-cost-of-ai-workloads-on-existing-infrastructure-alongside-new-distributed-kv-caching-capability)).
  - **B+ tree sorted sets (`9.2`)**: 36–43% lower memory overhead per member and up to 105% faster updates on million-entry sets.
  - **Hashtable rewrite (`8.1`)**: ~20 B saved per KV without TTL (~30 B with TTL), iterators up to 3.5x faster.
- **Vendor / Ecosystem Claims (Treat as Upper Bounds Until Workload-Tested)**:
  - Valkey `9.0` scaling claim of 2,000 cluster nodes and >1 billion req/s ([OSStend Valkey Guide](https://www.osstend.com/learn/valkey-guide)).
  - LMCache + Valkey `9.2` press-release claims of up to 40% lower AI inference spend and up to 80% lower time-to-first-token (highly dependent on prompt prefix reuse ratio and network fabric).

## 4. Failure Modes, Security Advisories & Operational Pitfalls

1. **Dec 9, 2026 Sentinel CVEs (`9.2.2` / `9.1.5` / `9.0.9` / `8.1.13` / `8.0.14` / `7.2.17`)**:
   - **`CVE-2026-125944`**: Sentinel `hello` messages could disclose the primary's password and redirect monitoring to an attacker-controlled address (`#5826`).
   - **`CVE-2026-125945`**: Sentinel configuration injection via a newline in a `hello` hostname (`#5827`) ([Valkey Releases](https://github.com/valkey-io/valkey/releases)).
2. **Feb 2026 Core / Bundle CVEs**: `CVE-2025-67733` (RESP injection via Lua `error_reply`), `CVE-2026-21863` (remote DoS via malformed cluster bus message), `CVE-2026-27623`, and `CVE-2026-21864` (malformed `RESTORE` DoS) ([`valkey-bundle` Releases](https://github.com/valkey-io/valkey-bundle/releases)).
3. **Early `9.2` Edge-Case Bugs Fixed in `9.2.2`**:
   - Forkless save crash when a command inside `EXEC` mutated an unpredictable key after `SWAPDB` (`#5113`).
   - Replica crash under `repl-diskless-load swapdb` during concurrent `CLUSTER MIGRATESLOTS` (`#5143`).
   - `SCRIPT DEBUG` leaking into other clients' Lua scripts (`#5596`) — strong argument for disabling the Lua module in `9.1+` unless explicitly required.
4. **Hot Hash Tags in Cluster Mode**: Transactions, Lua scripts, and multi-key reads require hash tags; a skewed hash tag still concentrates traffic onto a single slot/shard (now observable natively via `HOTKEYS GET` / `hotkeys-top-k`).
5. **Operator Maturity Gap**: Until the official Kubernetes Operator hits `1.0` (targeted Jan 2027), clustered deployments on Talos Kubernetes still require StatefulSet + custom init/rebalance automation or a third-party operator.

## 5. Cross-Platform, Wasm & Android Implications

- **Server-Side Only**: Valkey is a C/C++ network daemon (Linux primary, macOS/BSD supported; RDMA acceleration Linux-only); it does not compile to Wasm or embed inside Android apps.
- **Client Interop**: RESP2/RESP3 wire compatibility means existing Rust (`fred`, `redis-rs`), Go, and TypeScript clients work cleanly against Valkey `9.2`, though new `9.2` commands (`INCREX`, `XACKDEL`, `XDELEX`, `HOTKEYS`, `PH*`) require raw command invocations until client wrappers add typed helpers.

## 6. Concrete Relevance to `developing-today/code`

- **`id` / `launchpad` / `super`**: Valkey `9.2.2` is the strongest BSD-licensed choice for ephemeral sessions, rate limiting (`INCREX` atomic increment + TTL), distributed short-lived caches, and stream fan-out (`XACKDEL` in `ACKED` mode) with **Lua disabled** and **ACL Roles** scoping per-service least privilege.
- **`fleet` & Talos Homelab**: Forkless `BGSAVE` directly eliminates the 2x RAM reservation tax on homelab nodes, and LZ4/Zstd compressed replication makes WAN/secondary-site standby replicas viable over residential uplinks.
- **What NOT to Use Valkey For**: Durable source-of-truth state, linearizable Raft consensus, or multi-shard ACID transactions — keep those in `rqlite` (small control planes) or CockroachDB/PostgreSQL.

## 7. Primary Citations

- [Valkey GitHub Releases (`9.2.2`, `9.1.5`, `9.0.9`, `8.1.13`)](https://github.com/valkey-io/valkey/releases)
- [Valkey 9.2 Release Announcement (`valkey.io`)](https://valkey.io/blog/valkey-9.2-release/)
- [Valkey 9.2 Download & Feature Summary](https://valkey.io/download/9.2/)
- [Valkey.io Homepage & Engineering Blog Index](https://valkey.io/)
- [Linux Foundation Press Release — Valkey 9.2 & Distributed KV Caching (Nov 19, 2026)](https://www.linuxfoundation.org/press/valkey-9.2-lowers-cost-of-ai-workloads-on-existing-infrastructure-alongside-new-distributed-kv-caching-capability)
- [`valkey-io/valkey-bundle` Releases](https://github.com/valkey-io/valkey-bundle/releases)
- [OSStend — Valkey in Production: Guide for Redis Users (2026)](https://www.osstend.com/learn/valkey-guide)
