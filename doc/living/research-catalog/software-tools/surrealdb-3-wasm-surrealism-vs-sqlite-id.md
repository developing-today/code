---
slug: surrealdb-3-wasm-surrealism-vs-sqlite-id
title: "Evaluating SurrealDB 3.0 (Surrealism Wasm Plugins + Graph/Vector) vs. Embedded SQLite for id"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - surrealdb-3-0-rust-multi-model-graph-wasm-extensions-2026.md
---

# Evaluating `SurrealDB 3.0` (`Surrealism` Wasm Plugins + Graph/Vector) vs. Embedded SQLite for `id`

## Starter Summary

Assesses [`SurrealDB 3.0`'s embedded Rust mode, synced writes, and `Surrealism` Wasm plugins](surrealdb-3-0-rust-multi-model-graph-wasm-extensions-2026.md) against SQLite + custom Rust graph/vector tables for `id`.

## Key Questions for `r2` Promotion

1. **Binary Size & Cold-Start**: Measure embedded `SurrealDB 3.0` binary size and compile time vs. `rusqlite`/`libsql`.
2. **Durability & Crash Testing**: Verify `SurrealDB 3.0`'s new synced-writes-by-default path under abrupt power-loss tests.

## Primary Citations

- [SurrealDB — `SurrealDB 3.0` Release Highlights](https://surrealdb.com/3.0)
