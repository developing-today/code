---
slug: turso-rust-mvcc-vs-sqlite-wal-for-id-local-first
title: "Benchmarking Turso (PRAGMA journal_mode = 'mvcc') vs. SQLite WAL for id Local-First & AgentFS"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - turso-rust-mvcc-sqlite-concurrent-writes-cmu-2026.md
---

# Benchmarking `Turso` (`PRAGMA journal_mode = 'mvcc'`) vs. `SQLite WAL` for `id` Local-First & `AgentFS`

## Starter Summary

Tests [`Turso`'s clean-room Rust MVCC engine and `AgentFS`](turso-rust-mvcc-sqlite-concurrent-writes-cmu-2026.md) against tuned `SQLite WAL` for concurrent local-first writes and safe AI-agent sandboxing in `id`.

## Key Questions for `r2` Promotion

1. **Write Contention & Memory Ceiling**: Measure `MvStore` RAM growth under large transactions and checkpoint pause latency vs. `SQLite WAL`.
2. **Wasm & Push/Pull Sync**: Evaluate `Turso`'s async-first `step()` in browser Wasm + Cloudflare edge sync.

## Primary Citations

- [CMU Database Group Talk Notes — `Turso` MVCC (Nov 21, 2026)](https://sparsenotes.com/posts/2026/11/turso-mvcc-sqlite-compatible-rdbms-mikael-francoeur/)
