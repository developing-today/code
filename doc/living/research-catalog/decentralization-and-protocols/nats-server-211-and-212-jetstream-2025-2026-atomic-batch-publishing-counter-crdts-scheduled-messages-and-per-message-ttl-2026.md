---
slug: nats-server-211-and-212-jetstream-2025-2026-atomic-batch-publishing-counter-crdts-scheduled-messages-and-per-message-ttl-2026
title: "NATS Server 2.11–2.12 JetStream (Dec 2025 – Mar 2026): Atomic Batch Publishing (ADR-50), Distributed Counter CRDTs (ADR-49), Delayed Schedules (ADR-51) & Per-Message TTL"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - nats-212-atomic-batch-and-per-message-ttl-for-fleet-and-super.md
---

# `NATS Server` `2.11`–`2.12` `JetStream` (Dec 2025 – Mar 2026): Atomic Batch Publishing (`ADR-50`), Distributed Counter CRDTs (`ADR-49`), Delayed Schedules (`ADR-51`) & Per-Message TTL

## Summary

Across **`NATS Server 2.11`** and **`2.12`**, `JetStream` absorbed four stateful distributed-systems primitives that previously required Redis, Kafka transactions, or custom cron workers: (1) **Per-Message TTL** (`2.11+`, `Nats-TTL` header + `Nats-TTL: never` + KV `KeyTTL()`), (2) **Atomic Batch Publishing** (`2.12`, `AllowAtomicPublish`, `ADR-50`) for all-or-nothing multi-message commits with optimistic sequence guards, (3) **Distributed Counter CRDTs** (`2.12`, `AllowMsgCounter`, `ADR-49`) supporting mirrorable/aggregatable increment/decrement streams, and (4) **Delayed Message Scheduling** (`2.12`, `AllowMsgSchedules`, `ADR-51`).

## Architecture & Evolution

- **Atomic Batch Publishing (`NATS 2.12`, `ADR-50`)**:
  - Messages carry `NATS-Batch-ID`, `NATS-Batch-Sequence`, and `NATS-Batch-Commit: true` on the final message; staged invisibly on the server (including replicated Raft streams) until commit so consumers never observe partial snapshots or half-written multi-event transactions.
  - Supports optimistic concurrency checks (`NATS-Expected-Last-Sequence`, `NATS-Expected-Last-Subject-Sequence` on message 1). Default limits: `1,000` msgs/batch, `50` in-flight batches/stream, `1,000` batches/server, `10s` inactivity timeout.
- **Per-Message TTL (`NATS 2.11+`), Counter CRDTs (`ADR-49`) & Schedules (`ADR-51`)**:
  - `Nats-TTL` gives each message or NATS KV key its own server-enforced expiry (`Nats-TTL: never` exempts permanent records from stream `MaxAge`).
  - `AllowMsgCounter` (`ADR-49`) maintains replicated/sourced CRDT counters natively inside JetStream; `AllowMsgSchedules` (`ADR-51`) handles delayed job/retry publication without external schedulers.

## Design Trade-Offs & Failure Modes

- **Strict Mode & Downgrade Discipline (`docs.nats.io`)**: `NATS 2.12` enables stricter request validation (`jetstream { strict: false }` temporary escape hatch if old clients break). If rolling back from `2.12`, downgrade **only to `v2.11.9+`**—earlier `2.11.x` nodes cannot safely isolate streams using `2.12` features into offline/unsupported mode.
- **Batch Abandonment Window**: Long-running producers taking `>10s` between batch messages will have their staged batch auto-abandoned unless server timeouts are tuned or batches are buffered client-side before sending.

## Cross-Platform, Wasm & Android Implications

- Single static Go server binary (`Talos`/Linux/macOS/Windows) with WebSocket transport for browser/Wasm clients and lightweight Rust (`async-nats`) clients for `Fleet`, `Super`, and `Launchpad`.

## Concrete Relevance to `developing-today/code`

- **Unified Event + Ephemeral KV Plane**: Apply **[`NATS 2.12` Atomic Batches, Per-Message TTL & Counter CRDTs to `Fleet` job orchestration and `Super` ephemeral state](nats-212-atomic-batch-and-per-message-ttl-for-fleet-and-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `NATS 2.12` `AllowAtomicPublish` (`ADR-50`), `AllowMsgCounter` (`ADR-49`), `AllowMsgSchedules` (`ADR-51`), `jetstream { strict: false }`, `>= v2.11.9` safe downgrade floor, `NATS-Batch-*` / `NATS-Expected-Last-*` headers, default batch limits (`1,000` msgs, `50`/stream, `1,000`/server, `10s` timeout), and `NATS 2.11+` `Nats-TTL` / `Nats-TTL: never` / KV `KeyTTL()` are verified directly from `docs.nats.io` and `synadia.com`.

## Primary Citations

- [NATS Official Docs — Upgrade to `NATS 2.12` (`ADR-49`, `ADR-50`, `ADR-51`, Strict Mode & `v2.11.9` Downgrade)](https://docs.nats.io/release-notes/upgrade-to-2.12)
- [Synadia Blog — Atomic Batch Publishing in `NATS 2.12` (Dec 17, 2025)](https://www.synadia.com/blog/atomic-batch-publishing-nats-2-12)
- [Synadia Blog — Per-Message TTL in `NATS 2.11+` (`Nats-TTL` & KV `KeyTTL()`, Mar 9, 2026)](https://www.synadia.com/blog/per-message-ttl-nats-2-11)
