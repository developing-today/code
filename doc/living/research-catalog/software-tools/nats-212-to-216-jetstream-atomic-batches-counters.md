# NATS Server 2.12–2.16 & JetStream API v2: Atomic Batches, CRDT Counters, Scheduling & Safe Stream Movement

- **Slug**: `nats-212-to-216-jetstream-atomic-batches-counters`
- **Category**: `software-tools`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [NATS JetStream API v2 Headers (`ADR-49`/`50`/`51`)](../protocols-standards/nats-adr49-adr50-adr51-jetstream-v2-headers.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)
  - [Multi-Transport Carriers](../topics-concepts/multi-transport-carriers.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)

## 1. Executive Summary & Release Cadence (2025–Late 2026)

Between March 2025 and December 2026, **NATS Server** (`nats-io/nats-server`, Apache-2.0, stewarded by Synadia) accelerated through **v2.11** (Mar 2025), **v2.12** (Sep 2025; Jepsen-audited at `2.12.1` in Dec 2025), **v2.14** (Apr 2026), **v2.15** (Nov 2026), and **v2.16** (late 2026). These releases elevated JetStream from a basic durable log into a multi-primitive distributed coordination fabric (JetStream API level 2) capable of replacing separate cron schedulers, atomic outbox queues, and global counter stores—while introducing post-quantum cryptography (PQC) guidance in December 2026.

## 2. Key Architectural Additions (Verified Upstream ADRs)

| Version / ADR                 | Capability                                                           | Mechanism & Wire Primitives                                                                                                                                                                         |
| :---------------------------- | :------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **2.11 (`ADR-41`, `ADR-31`)** | Per-message TTL, consumer pausing, OTel tracing, batched direct-gets | `allow_msg_ttl` (`ttl` seconds or `:never` to override `max_age`), `pause_consumer`/`resume_consumer` without dropping messages, pull consumer priority groups, OpenTelemetry message path tracing. |
| **2.12 (`ADR-50`)**           | **Atomic Batch Publishing**                                          | All-or-nothing multi-message writes using `Nats-Batch-Id`, `Nats-Batch-Sequence`, and `Nats-Batch-Commit` headers.                                                                                  |
| **2.12 (`ADR-51`)**           | **Delayed Message Scheduling**                                       | Cron/interval/one-shot delayed delivery via `Nats-Schedule` (`@at`, `@hourly`, `@every 1m`), `Nats-Schedule-Target`, `Nats-Schedule-Source`, `Nats-Schedule-TTL`, and `Nats-Schedule-Next`.         |
| **2.12 (`ADR-49`)**           | **CRDT Distributed Counters**                                        | Conflict-free global counting across streams/mirrors using `Nats-Incr` headers (convergent across multi-region leaf/supercluster topologies).                                                       |
| **2.12 (`ADR-42`, `ADR-55`)** | Prioritized Priority Groups, Mirror Promotion & Trusted Proxies      | Overflow/pinned/prioritized pull routing; promote a mirror into a standalone stream by removing mirror config; opt-in async stream writes; default `max_buffered_msgs` raised 10x to `100,000`.     |
| **2.15 (Nov 2026)**           | **Safe Stream Scaling & Movement**                                   | Zero-downtime stream placement changes and replica scaling across JetStream clusters without manual drain gymnastics.                                                                               |
| **2.16 (`ADR-15` v2)**        | **11-Token JetStream ACK Subjects**                                  | Expanded default JetStream acknowledgement subject format (11 tokens); requires updated client SDKs to parse metadata cleanly.                                                                      |

## 3. Design Trade-offs & Failure Modes

- **Client SDK Skew on 2.16 11-Token ACKs**: Verified in `nats-pure.rb` release notes—older client libraries that assume the legacy 9-token JetStream ACK subject format fail to parse message metadata against `nats-server 2.16+`, breaking pull/push consumers and KV watchers. Always upgrade client SDKs (Go, Rust `async-nats`, JS `nats.ws`) before rolling servers to `2.16`.
- **WebSocket Frame Coalescing Bugs**: `nats-server 2.12.2+` can coalesce multiple protocol lines (such as `PONG` and `INFO`) into a single WebSocket frame, tripping naive line-per-frame client parsers.
- **JetStream Memory & Raft Anti-Patterns**: Synadia's June 2026 anti-patterns guidance and August 2025 memory analysis emphasize avoiding tens of thousands of tiny 3-replica Raft streams (each stream carries Raft heartbeat and metadata overhead); prefer subject-multiplexed streams with filtered/partitioned consumer groups (July 2026) and S2 compression.
- **Optimistic Concurrency vs. Locks**: Use JetStream expected-sequence headers (`Nats-Expected-Last-Subject-Sequence`) for lock-free CAS updates rather than distributed locks over KV.

## 4. Cross-Platform, Wasm & Edge Implications

- **Browser / Wasm**: NATS speaks native WebSockets (`nats.ws`), enabling browser tabs and Cloudflare Workers to subscribe/publish directly into JetStream streams and KV buckets without a custom REST bridge.
- **Android / Edge Leaf Nodes**: Embedded NATS leaf nodes on ARM64 Linux or edge gateways buffer JetStream writes offline and automatically sync CRDT counters (`ADR-49`) and mirrors upon reconnection.

## 5. Relevance to `developing-today/code` (`Fleet`, `Super`, `id`, `Launchpad`)

- **Replace Ad-Hoc Outbox & Cron Glue (`Super` / `Fleet`)**: Atomic batch publishing (`ADR-50`) + delayed message scheduling (`ADR-51`) + per-message TTL (`2.11`) allow `Fleet` watchdogs and `Super` orchestrators to schedule retries, heartbeats, and multi-event commits inside one JetStream cluster.
- **Global Telemetry & Quota Counters (`id`)**: `ADR-49` CRDT counters provide lightweight, partition-tolerant usage and leaderboard-event aggregation across edge leaf nodes without cross-region Raft write stalls.

## 6. Primary Citations & Links

- [Synadia Open Source Blog Archive (NATS 2.12–2.15, Jepsen 2.12.1, PQC Dec 2026)](https://www.synadia.com/blog/categories/open-source)
- [NATS Server Version & ADR Changelog Summary (2.0–2.14, Dec 2026)](https://wener.me/notes/queue/nats/version)
- [nats-pure.rb Release Notes (nats-server 2.11–2.16 Protocol Compatibility)](https://github.com/nats-io/nats-pure.rb/releases)
