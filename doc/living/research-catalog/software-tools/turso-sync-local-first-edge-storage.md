---
slug: turso-sync-local-first-edge-storage
title: "Turso Sync & Page-Level BYOK Encryption for Offline-First Local Apps"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - turso-rust-sqlite-mvcc-io-uring-2026.md
  - ../crosscutting/offline-sync-revalidation.md
---

# Turso Sync & Page-Level BYOK Encryption for Offline-First Local Apps

## Starter Summary

**Turso Sync** pairs an embedded local [Turso Database](turso-rust-sqlite-mvcc-io-uring-2026.md) file (supporting offline reads/writes and `BEGIN CONCURRENT` MVCC) with bidirectional push/pull replication to Turso Cloud and page-level encryption at rest (with BYOK support).

## Key Questions for `r2` Promotion

1. **Conflict Resolution Semantics**: How does Turso Sync reconcile concurrent offline writes from multiple devices—WAL frame rebase, LWW, or explicit conflict hooks—compared to CRDTs and ElectricSQL?
2. **Page-Level Encryption Overhead**: What is the CPU/I/O overhead and key-rotation story for page-level BYOK encryption on mobile/Wasm devices?
3. **Self-Hosted Sync**: Can Turso Sync run against a self-hosted server/bucket (e.g., Cloudflare R2) or is it tied to Turso Cloud?

## Primary Citations

- [Turso vs. SQLite Comparison & Sync Overview](https://turso.tech/comparisons/sqlite)
