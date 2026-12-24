---
slug: turso-rust-sqlite-mvcc-and-sync-vs-rusqlite-for-id-and-launchpad
title: "Evaluating Turso Rust SQLite (MVCC, tantivy FTS & @tursodatabase/sync) vs. rusqlite for id & Launchpad"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - turso-database-formerly-limbo-rust-sqlite-rewrite-2025-2026-io-uring-mvcc-begin-concurrent-tantivy-fts-dbsp-and-sync-2026.md
---

# Evaluating `Turso` Rust SQLite (`MVCC`, `tantivy` FTS & `@tursodatabase/sync`) vs. `rusqlite` for `id` & `Launchpad`

## Starter Summary

Compares [`Turso` (`tursodatabase/turso`, MIT Rust `io_uring`/Wasm SQLite rewrite with `MVCC` & `tantivy` FTS)](turso-database-formerly-limbo-rust-sqlite-rewrite-2025-2026-io-uring-mvcc-begin-concurrent-tantivy-fts-dbsp-and-sync-2026.md) against `rusqlite` / `libSQL` for `id` and `Launchpad`.

## Key Questions for `r2` Promotion

1. **Wasm & Mobile Footprint**: Compare compiled `wasm32` and Android `arm64` binary sizes vs. C `sqlite3`.
2. **GA Readiness Gate**: Track `MVCC` + encryption-at-rest stability milestones before adopting in production `id`.

## Primary Citations

- [Turso Blog — Introducing `Limbo` (`tursodatabase/turso`)](https://turso.tech/blog/introducing-limbo-a-complete-rewrite-of-sqlite-in-rust)
