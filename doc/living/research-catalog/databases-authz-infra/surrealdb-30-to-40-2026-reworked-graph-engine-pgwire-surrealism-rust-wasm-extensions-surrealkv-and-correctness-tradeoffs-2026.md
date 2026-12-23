---
slug: surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026
title: "SurrealDB 3.0–4.0 (Feb–Dec 2026): Reworked Graph Engine, PostgreSQL Client Protocol, Surrealism Rust-to-Wasm Extensions (.surli), SurrealKV & Production Correctness Caveats"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - surrealkv-and-surrealism-wasm-extension-audit-for-atlas.md
  - openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md
---

# `SurrealDB` `3.0`–`4.0` (Feb–Dec 2026): Reworked Graph Engine, PostgreSQL Client Protocol, `Surrealism` Rust-to-Wasm Extensions (`.surli`), `SurrealKV` & Production Correctness Caveats

## Summary

Across **`SurrealDB 3.0`** (Feb 2026), **`3.3.0`–`3.3.4`** (Sep–Oct 2026), and **`4.0`** (Nov 2026), SurrealDB expanded its Rust multi-model database (document, relational, graph, vector, live queries) with a **reworked graph engine**, **PostgreSQL client compatibility**, **`Surrealism` / `4.0` Rust-to-Wasm `.surli` extensions** (`DEFINE EXTENSION ext::`), **`@surrealdb/node-native` & `@surrealdb/wasm-native`**, **`Earth`** (serverless on Cloudflare), and embedded **`SurrealKV`**. At the same time, its `3.3.x` release notes and practitioner reports highlight **serious historical distributed-transaction and security-bug churn** that warrants caution for mission-critical OLTP.

## Architecture & Key Capabilities

- **Multi-Model + Wasm Extensions (`Surrealism` -> `4.0` Extensions)**:
  - Write custom database functions in Rust, compile to a `.surli` Wasm archive (`surreal ext build`), and load directly into the database via `DEFINE EXTENSION ext::` (`SURREAL_CAPS_ALLOW_EXPERIMENTAL=files,surrealism`).
  - Transactions execute under **snapshot isolation** with commit-time write-write conflict detection; `3.3.0` introduced streaming results, faster graph traversals with data-carrying edges, pre-filtered vector search, and PostgreSQL client connectivity.
  - `SurrealKV` targets lightweight embedded desktop/edge storage where heavy server engines are unsuitable.

## Design Trade-Offs & Failure Modes

- **Distributed Consensus & Security Churn (`3.3.0`–`3.3.1`)**:
  - `3.3.0` fixed multiple severe `SurrealDS` Enterprise bugs: concurrent read-modify-writes both committing (losing acknowledged writes and duplicating `UNIQUE` keys), RocksDB range-delete visibility bugs, backup coordinators deciding transactions differently from original coordinators, and indeterminate commits previously misreported as definite failures (now `CommitOutcomeUnknown`).
  - `3.3.1` (Oct 6, 2026) patched a **high-severity capability bypass** and vector-index record loss.
- **Practitioner Caution**: `r/rust` production users (May 2026) cite earlier memory leaks, downtime, and "too many ways to model relationships" bloat—meaning `PostgreSQL` or `CockroachDB` LTS remain far safer defaults for core transactional state.

## Concrete Relevance to `developing-today/code`

- **Embedded KV & Wasm UDF Pattern**: Audit **[`SurrealKV` and `Surrealism` `.surli` Wasm extensions for `Atlas` / local-first prototypes](surrealkv-and-surrealism-wasm-extension-audit-for-atlas.md)** while keeping core OLTP on proven stores.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `SurrealDB 3.0` (Feb 2026), `3.3.0` (Sep 24, 2026: PostgreSQL client support, reworked graph engine, `@surrealdb/node-native`/`wasm-native`, `SurrealDS` RMW/RocksDB/coordinator/`CommitOutcomeUnknown` fixes), `3.3.1` (Oct 6, 2026: high-severity capability bypass fix), `4.0` extension rename (`DEFINE EXTENSION ext::`, `.surli`), snapshot isolation, and `SurrealKV` are verified directly from `surrealdb.com` and `r/rust`.
- **Vendor Claims**: `141k ops/s` CRUD and `164x` faster scans vs. `2.x` are vendor-published benchmarks and should be independently reproduced.

## Primary Citations

- [SurrealDB Changelog — `3.3.0` & `3.3.1` Release Notes (Sep–Oct 2026)](https://surrealdb.com/changelog/surrealdb/3.3.0)
- [SurrealDB Blog — Building Rust-to-Wasm Extensions (`Surrealism` / `4.0` `DEFINE EXTENSION`, Mar–Nov 2026)](https://surrealdb.com/blog/how-to-use-surrealism-to-build-your-own-custom-surrealdb-extensions)
- [Reddit `r/rust` — `SurrealDB 3.x` Benchmarks, Snapshot Isolation, `SurrealKV` & Production Feedback (May 29, 2026)](https://www.reddit.com/r/rust/comments/1tr2s4i/surrealdb_announces_new_3x_benchmarks/)
