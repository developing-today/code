---
slug: tanstack-db-reactive-client-store-sync
title: "TanStack DB (2025–2026): Reactive Client Collections & Live Queries Over Arbitrary APIs"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - zero-10-vs-electricsql-local-first-postgres-sync-2026.md
---

# TanStack DB (2025–2026): Reactive Client Collections & Live Queries Over Arbitrary APIs

## Starter Summary

Compared alongside [Rocicorp `Zero 1.0` and ElectricSQL](zero-10-vs-electricsql-local-first-postgres-sync-2026.md), **TanStack DB** layers reactive client-side collections, incremental live queries, and optimistic transactional mutations directly on top of TanStack Query without requiring Postgres logical replication middleware.

## Key Questions for `r2` Promotion

1. **Differential Dataflow Client Joins**: Measure client-side join latency and memory overhead on 10k–100k row collections in browser dashboards.
2. **Backend-Agnostic Sync**: Evaluate pairing TanStack DB with Rust `axum` SSE/WebSocket diff streams in `launchpad` and `super`.

## Primary Citations

- [Kanopy Labs — TanStack DB vs ElectricSQL vs Zero (Sep 7, 2026)](https://kanopylabs.com/blog/tanstack-db-vs-electricsql-vs-zero-sync)
