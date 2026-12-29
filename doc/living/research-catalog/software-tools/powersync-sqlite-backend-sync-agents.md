---
slug: powersync-sqlite-backend-sync-agents
title: "PowerSync: Bi-Directional Postgres/MySQL/MongoDB-to-SQLite Sync for Apps and Agent Sandboxes"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - rocicorp-zero-10-zql-server-authoritative-sync.md
---

# PowerSync: Bi-Directional Postgres/MySQL/MongoDB-to-SQLite Sync for Apps and Agent Sandboxes

## Starter Summary

**PowerSync** (open-source, self-hostable) maintains a consistent, causally ordered local **SQLite** database (persistent or in-memory) on web, mobile, desktop, and headless agent sandboxes, syncing bi-directionally with existing Postgres, MySQL, MongoDB, SQL Server, or Azure DocumentDB backends using JWT authentication and custom backend write APIs.

## Key Questions for `r2` Promotion

1. **Sync Rules & AuthZ Coupling**: Inspect how PowerSync Sync Rules enforce row-level tenant isolation compared to OpenFGA/SpiceDB.
2. **Headless Agent Sandbox Use**: Evaluate PowerSync's in-memory SQLite mode for giving isolated coding/research agents instant local query access to `fleet`/`atlas` state.

## Primary Citations

- [PowerSync — Backend DB to SQLite Sync Engine](https://powersync.com/)
