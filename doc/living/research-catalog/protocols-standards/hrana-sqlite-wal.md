---
created: 2026-12-20
last-modified: 2026-12-20
revision: 1
---

# Hrana & SQLite WAL Replication Semantics

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#28666, #28659, #27686, #28444`
- **Related Entries:** [`turso-libsql.md`](../software-tools/turso-libsql.md), [`cloudflare-workerd.md`](../software-tools/cloudflare-workerd.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

Hrana is a lightweight protocol for remote SQLite execution over WebSockets and HTTP pipelines (created for libSQL/Turso), pairing naturally with Write-Ahead Logging (WAL) frame replication for embedded local-first replicas.

## 2. Architecture / Mechanics / Specification

- **Hrana Pipelining:** Multiplexes SQL streams, interactive transactions, and batched statements over a single HTTP or WebSocket connection to amortize edge RTT.
- **SQLite WAL Frames:** Appends committed pages sequentially to a WAL file, enabling atomic snapshots, concurrent readers alongside a single writer, and frame-index incremental sync.
- **Conflict Boundaries:** Single-writer primary serializes writes while read replicas serve local `<1 ms` reads at a bounded replication lag.

## 3. State of the Art & Prior Art

- **Comparison:** Cloudflare D1/DO SQLite binds compute directly to single-region/object storage; libSQL embedded replicas keep read latency sub-millisecond on client/edge devices with asynchronous write forwarding.
- **Risks:** Unbounded WAL growth during stalled checkpoints, split-brain writes if lease fencing lapses, and HTTP egress costs on chatty sync loops.

## 4. Related Entities for Recursive Discovery

- `content-addressed-bao-merkle` (queued Pass 2 discovery) — verifiable chunked snapshots for cold SQLite backups.
- `crdts-vs-operational-transform.md` — application-level merge models beyond single-writer WAL.

## Supplemental: Relevance to `developing-today/code`

Relevant to `pkgs/d1-gateway/` (Turso-protocol endpoint over D1), `doc/living/turso-cloudflare-integration.md` (`#8805`, currently `BLOCKED` on missing `turso` CLI/tokens), and `pkgs/id/hosted-worker/` tenancy D1 (`daf46d3c-3961-4ed7-8318-cf0bec6d2294`).

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
