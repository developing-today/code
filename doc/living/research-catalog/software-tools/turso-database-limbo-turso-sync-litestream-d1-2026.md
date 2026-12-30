---
slug: turso-database-limbo-turso-sync-litestream-d1-2026
title: "Local-First & Edge SQLite in Late 2026: Turso Database (Limbo Rust Rewrite + Turso Sync), Supabase Acquisition, Litestream 0.5 & Cloudflare D1"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - turso-database-rust-mvcc-vs-cloudflare-d1-litestream.md
  - ../crosscutting/latency-ladder.md
---

# Local-First & Edge SQLite in Late 2026: `Turso Database` (`Limbo` Rust Rewrite + `Turso Sync`), Supabase Acquisition, `Litestream 0.5` & Cloudflare `D1`

## Summary

The production SQLite ecosystem reshaped dramatically across 2025–2026: **Turso** pivoted from `libSQL` to **`Turso Database`** (formerly `Limbo`, a full Rust rewrite of SQLite with `BEGIN CONCURRENT` MVCC, `0.8.3` Oct 2026) and shipped logical **`Turso Sync`** (`push()`/`pull()`, Nov 16, 2026) right after **Supabase announced its acquisition of Turso** (Oct 2, 2026). Meanwhile, **`Litestream 0.5`** returned with an LTX format + object-storage read-replica VFS, and **Cloudflare `D1`** shipped free global read replication via its Sessions API.

## Architecture & Evolution

- **`Turso Database` (`Limbo`) & `Turso Sync` (Dec 2024 -> Nov 2026)**:
  - **Rust Rewrite**: Announced Dec 10, 2024 as `Limbo` -> renamed `Turso Database` (`0.8.3` on npm Oct 2026, still pre-`1.0`); introduces `BEGIN CONCURRENT` MVCC writes while keeping client libraries open source (Turso's multitenant server is closed source, and geographic edge replicas were dropped for new accounts in Jan 2025).
  - **`Turso Sync` (Nov 16, 2026)**: Replaces WAL frame/page shipping with a **logical change stream** split into explicit `push()` and `pull()` calls (last-push-wins conflict resolution). Benchmarks report **2.1x faster** initial downloads and **1.2x faster** batched sync using **~1/4 the bytes** of Embedded Replicas.
  - **Corporate Change**: **Supabase announced acquiring Turso on Oct 2, 2026** alongside a $150M round, committing to keep Turso Cloud running and `Turso Database` open source.
- **Peer SQLite Production Options (Dec 2026)**:
  - **`Litestream 0.5.x`** (Oct 2025+): New LTX file format, point-in-time restore/compaction, and a **VFS for read replicas directly from object storage** (filling the gap left when Fly.io sunset LiteFS Cloud in 2024).
  - **Cloudflare `D1`**: Global read replication via the Sessions API (public beta Apr 2025, no extra fee); Workers Paid ($5/mo) includes 25B row reads and 50M row writes/month, then $0.001/M reads and $1/M writes.

## Design Trade-Offs & Failure Modes

- **Browser Wasm Constraints (`@tursodatabase/database-wasm 0.8.3`)**: Uses `SharedArrayBuffer` between main thread and its OPFS Web Worker—requiring **`COOP`/`COEP` headers** (which can break third-party iframes/OAuth popups)—and **locks the OPFS file to a single browser tab**, forcing apps to implement multi-tab leader election.
- **Last-Push-Wins & Pre-`1.0` Risk**: `Turso Sync` is last-push-wins (not a semantic CRDT for concurrent rich text), `Turso Database` is pre-`1.0`, and Cloudflare `D1` bills every row touched by unindexed full table scans.

## Cross-Platform, Wasm & Android Implications

- Pure-Rust `Turso Database` runs natively on Linux/macOS/Windows/Android/iOS and in browsers via OPFS Wasm (`COOP`/`COEP` required); `libsql-wasm-experimental` is stale (SQLite `3.44.0`, no sync/encryption).

## Concrete Relevance to `developing-today/code`

- **Edge & Local-First Storage (`id`, `launchpad`, Cloudflare)**: Pair **[Cloudflare `D1` (for Workers edge metadata) or `Litestream 0.5` (for sovereign Nix/S3/R2 SQLite) with `Turso Database`](turso-database-rust-mvcc-vs-cloudflare-d1-litestream.md)** once `1.0` stabilizes—using CRDTs (Loro/Automerge/Yjs) rather than last-push-wins for collaborative fields.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Limbo` announcement (`2024-12-10`), Jan 2025 edge-replica deprecation for new accounts, Oct 8, 2025 `@tursodatabase/database-wasm`, Oct 2, 2026 Supabase acquisition of Turso, `0.8.3` npm release (`2026-10-12`), Nov 16, 2026 `Turso Sync` logical `push()`/`pull()` benchmarks (2.1x fresh / 1.2x batched / ~1/4 bytes, last-push-wins), `COOP`/`COEP` + single-tab OPFS lock, `Litestream 0.5.0` (Oct 2025 LTX + object-storage VFS), and Cloudflare `D1` global read replication + pricing are verified from `turso.tech/blog`, `kanopylabs.com` (Dec 4, 2026), and `rxdb.info` (Oct 27, 2026).

## Primary Citations

- [Turso Blog — `Turso Sync`: Local-First SQLite with Push and Pull (Nov 16, 2026)](https://turso.tech/blog/turso-sync-local-first-sqlite-with-push-and-pull)
- [Kanopy Labs — SQLite for Production: Turso vs. LiteFS vs. Cloudflare D1 in 2026 (Dec 4, 2026)](https://kanopylabs.com/blog/sqlite-for-production-turso-litefs-d1)
- [RxDB — Technical Audit of `Turso Database` (`0.8.3`) & `libSQL` Wasm Browser Limits (Oct 27, 2026)](https://rxdb.info/articles/alternatives/turso-alternative.html)
