---
slug: turso-database-rust-mvcc-vs-cloudflare-d1-litestream
title: "Choosing Between Turso Database (Rust MVCC), Litestream 0.5 VFS & Cloudflare D1 for id & launchpad"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - turso-database-limbo-turso-sync-litestream-d1-2026.md
---

# Choosing Between `Turso Database` (Rust MVCC), `Litestream 0.5` VFS & Cloudflare `D1` for `id` & `launchpad`

## Starter Summary

Turns the [2026 local-first/edge SQLite landscape](turso-database-limbo-turso-sync-litestream-d1-2026.md) into a concrete storage-selection guide across Cloudflare `D1`, `Litestream 0.5` + R2/S3 read-replica VFS, and `Turso Database` (`BEGIN CONCURRENT` MVCC).

## Key Questions for `r2` Promotion

1. **`Litestream 0.5` VFS on Cloudflare R2**: Measure cold-read latency and LTX compaction cost on R2 vs. `D1` Sessions API.
2. **Multi-Tab Browser SQLite**: Evaluate whether OPFS + `BroadcastChannel` leader election is worth the `COOP`/`COEP` cost for `id`.

## Primary Citations

- [Kanopy Labs — SQLite for Production in 2026 (Dec 4, 2026)](https://kanopylabs.com/blog/sqlite-for-production-turso-litefs-d1)
