# Google Zanzibar: Zookies, Leopard Index & the New Enemy Problem

- **Status**: Starter Draft
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`b010`)
- **Last Verified**: 2026-12-21
- **Related Issues**: `#20785`
- **Related Catalog Entries**:
  - [CockroachDB Multi-Region Architecture](../software-tools/cockroachdb-multi-region-pebble-survival-goals.md)
  - [Lane 4 Batch 010 Status](../STATUS-lane4-b010.md)

## Summary

Google's **Zanzibar** (USENIX ATC '19) global authorization system backs ReBAC engines such as SpiceDB and OpenFGA. Its two defining innovations are **Zookies** (opaque consistency tokens that defeat the "new enemy" problem) and the **Leopard** denormalized group index for sub-millisecond evaluation of deeply nested group hierarchies.

## Core Mechanics

- **The New Enemy Problem & Zookies**: Without causal ordering between ACL revocations and content edits across distributed replicas/caches, a revoked user can read newly added content evaluated against a stale ACL snapshot. Zanzibar issues an opaque **Zookie** encoding an externally consistent Spanner timestamp; clients store the Zookie atomically alongside content and pass it back on `Check`/`Read`/`Expand` calls as a minimum snapshot-freshness floor.
- **Adaptive Default Staleness**: When no Zookie is provided, Zanzibar uses a binomial proportion confidence interval and two-proportion z-test over Spanner out-of-zone read hints to pick the freshest staleness bound served locally without cross-region round trips.
- **Leopard Index**: Pre-computes transitive group membership sets and watches incremental change streams, answering deeply nested group checks in `< 150 μs` median (`< 1 ms` p99) in the Zanzibar paper's 7-day production trace.

## Open Research Questions

- Implementing lightweight Zookie-equivalent causal revision tokens (`at_least_rev`) in `id` / Fleet local-first sync and ReBAC checks without requiring Spanner TrueTime.

## Verified References

- [The Google Zanzibar Paper — Annotated by AuthZed](https://authzed.com/zanzibar)
- [What Are Zookies in Google Zanzibar? Consistency Tokens Explained (Dec 2026)](https://vertexfrontier.com/what-are-zookies-zanzibar-consistency-tokens/)
