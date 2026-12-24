# SpiceDB Materialize: Precomputed ReBAC Permission Graphs

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `software-tool`
- **Lane:** `lane-4 (databases-authz-infra)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`authz-check-latency-budgets-edge-caching.md`](../topics-concepts/authz-check-latency-budgets-edge-caching.md), [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**Materialize** is a companion service to **SpiceDB** that precomputes permission query results from relationship-graph changes so SpiceDB can dispatch subqueries to pre-materialized answers instead of walking wide or deeply nested relations at check time ([AuthZed Performance Docs](https://authzed.com/docs/spicedb/ops/performance)).

## 2. Architecture / Mechanics (Starter Summary)

- **Dispatch integration**: When enabled, SpiceDB dispatches eligible subqueries to Materialize, cutting tail latency on "wide arrow" relations and large `LookupResources`/`LookupSubjects` fan-outs.
- **Pending deep research**: Incremental view maintenance (IVM) architecture, storage amplification on dense org hierarchies, consistency lag vs. `ZedToken` freshness guarantees, and licensing/self-hosting boundaries (Open Source SpiceDB vs. AuthZed Enterprise/Dedicated).

## 3. Related Entities & Relevance to `developing-today/code`

- Pairs with [`authz-check-latency-budgets-edge-caching.md`](../topics-concepts/authz-check-latency-budgets-edge-caching.md) for evaluating when `id` or `Super` permission graphs outgrow pure on-demand L1 dispatch caching.

## 4. Primary Citations & Links

- [Improving Performance — AuthZed / SpiceDB Docs](https://authzed.com/docs/spicedb/ops/performance)
- [How Caching Works in SpiceDB — AuthZed Engineering](https://authzed.com/blog/how-caching-works-in-spicedb)
