---
slug: surrealdb-4-cloudflare-earth-and-wasm-plugins-evaluation
title: "Evaluating SurrealDB 4.x (Cloudflare Earth Serverless, Wasm Plugins & Agent Memory) for Fleet & Super"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - ladybugdb-kuzu-successor-surrealdb-3-to-4-and-falkordb-graph-databases-2026.md
---

# Evaluating `SurrealDB 4.x` (`Cloudflare Earth` Serverless, Wasm Plugins & Agent Memory) for `Fleet` & `Super`

## Starter Summary

Evaluates [`SurrealDB 3.0`–`4.1` (Rust, Wasm plugins inside `SurrealQL`, `SurrealDB Earth` on Cloudflare, built-in Agent Memory + MCP)](ladybugdb-kuzu-successor-surrealdb-3-to-4-and-falkordb-graph-databases-2026.md) for `Fleet`/`Super` edge state.

## Key Questions for `r2` Promotion

1. **License & Stability Check**: Verify `SurrealDB 4.x` BSL vs. community license terms and test query-planner stability on real multi-hop graph queries.
2. **Cloudflare Earth Latency**: Compare `SurrealDB Earth` against Cloudflare D1/Durable Objects.

## Primary Citations

- [`SurrealDB` — Release Notes (`3.0`–`4.1.2`, Dec 18, 2026)](https://surrealdb.com/releases)
