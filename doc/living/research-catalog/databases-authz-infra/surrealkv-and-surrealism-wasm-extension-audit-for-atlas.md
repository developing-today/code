---
slug: surrealkv-and-surrealism-wasm-extension-audit-for-atlas
title: "Auditing SurrealKV & Surrealism .surli Wasm Extensions for Atlas Local-First Prototypes"
category: databases-authz-infra
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md
---

# Auditing `SurrealKV` & `Surrealism` `.surli` Wasm Extensions for `Atlas` Local-First Prototypes

## Starter Summary

Applies [`SurrealDB 3.0`–`4.0`'s `Surrealism` `.surli` Wasm extensions, `SurrealKV`, and `3.3.x` correctness audit](surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md) to `Atlas` embedded storage evaluation.

## Key Questions for `r2` Promotion

1. **Embedded Footprint**: Benchmark `SurrealKV` resident RAM and crash recovery vs. `SQLite` / `redb` / `Fjall`.
2. **Wasm UDF Overhead**: Measure `.surli` extension call latency inside graph queries.

## Primary Citations

- [SurrealDB Blog — `Surrealism` / `4.0` Extensions](https://surrealdb.com/blog/how-to-use-surrealism-to-build-your-own-custom-surrealdb-extensions)
