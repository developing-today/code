# Turso & libSQL

- **Status:** `Active Baseline`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#8805`, `#5468`, `#6581`, `#5690`–`#5693`
- **Related Entries:** [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md), [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

libSQL is an open-source, Apache-2.0 fork of SQLite adding remote HTTP/WebSocket transport (Hrana), WAL replication, virtual WAL, and embedded replicas. Turso is the managed cloud service offering globally replicated libSQL databases with database-per-tenant patterns.

## 2. Architecture / Mechanics / Specification

- Single-writer primary with asynchronous read replicas and local embedded replicas.
- Hrana protocol multiplexes SQL pipelines over HTTP or WebSockets for edge runtimes.
- Supports standard SQLite pragmas, FTS5, and strict foreign keys.

## 3. State of the Art & Prior Art

Comparable to Cloudflare D1, LiteFS, rqlite, and Neon serverless Postgres. Strengths: sub-millisecond local reads via embedded replicas, clean SQLite file portability. Limits: single-writer throughput ceiling per database and free/starter storage quota management (`5 GB` plan cap referenced in census).

## 4. Related Entities for Recursive Discovery

- Hrana wire protocol
- SQLite WAL & checkpointing internals
- LiteFS / rqlite / dqlite

## Supplemental: Relevance to `developing-today/code`

- Joint pattern doc: [`doc/living/turso-cloudflare-integration.md`](../../turso-cloudflare-integration.md) ("ledger in Turso, edge on Cloudflare").
- `fleet-queue` runs on Turso (`pkgs/fleet/crates/fleet-queue/src/turso_queue.rs`).
- Current VM blocker: `turso` CLI and `TURSO_API_TOKEN`/`TURSO_AUTH_TOKEN`/`LIBSQL_AUTH_TOKEN` are unset, so live storage checks (`turso-atlas-v2-storage-meter-recheck`) and migrations are logged `BLOCKED` in the ledger.
