---
slug: rocicorp-zero-10-zql-server-authoritative-sync
title: "Rocicorp Zero 1.0 (Jun 2026): zero-cache SQLite Replica, ZQL & Server-Authoritative Mutators"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - powersync-sqlite-backend-sync-agents.md
  - ../crosscutting/latency-ladder.md
---

# Rocicorp Zero `1.0` (Jun 2026): `zero-cache` SQLite Replica, ZQL & Server-Authoritative Mutators

## Starter Summary

Reaching `1.0` in June 2026 (Apache-2.0 self-hostable), **Rocicorp Zero** puts a stateful `zero-cache` middleware (Replication Manager + horizontally scalable View Syncers) in front of Postgres 15+ via logical replication, serving `< 5ms` cached client reads via **ZQL** (~232 KB gzipped JS client, no Wasm) with **50–200ms** incremental WebSocket sync and **server-authoritative** TypeScript mutators that roll back rejected optimistic writes.

## Key Questions for `r2` Promotion

1. **Postgres Limitations**: Evaluate current status of Postgres views, array columns, and JSON filtering gaps in Zero `1.0+`.
2. **Zero vs. PowerSync vs. Automerge/Keyhive**: Map which `launchpad`/`id` surfaces need server-authoritative Postgres sync vs. true offline E2EE CRDTs.

## Primary Citations

- [Kanopy Labs — TanStack DB vs ElectricSQL vs Zero (Sep 7, 2026)](https://kanopylabs.com/blog/tanstack-db-vs-electricsql-vs-zero-sync)
