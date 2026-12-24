---
slug: spicedb-authzed-vs-openfga-permify-zanzibar-rebac-2026
title: "Zanzibar ReBAC Engines in Late 2026: SpiceDB (ZedToken, AuthZed Materialize) vs. OpenFGA & Permify"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - spicedb-zedtoken-cockroachdb-rebac-for-super.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# Zanzibar ReBAC Engines in Late 2026: `SpiceDB` (`ZedToken`, `AuthZed Materialize`) vs. `OpenFGA` & `Permify`

## Summary

Among open-source **Google Zanzibar** Relationship-Based Access Control (ReBAC) implementations in late 2026, **`SpiceDB` (AuthZed)**, **`OpenFGA` (CNCF / Okta)**, and **`Permify`** diverge sharply on **New-Enemy consistency tokens**, **large-list / AI-retrieval indexing**, and **datastore flexibility**. `SpiceDB` tracks the 2019 Zanzibar paper most closely via `ZedToken`s, a streaming `Watch API`, consistent-hash dispatch, and Leopard-inspired **`AuthZed Materialize`**.

## Architecture & Evolution

- **Consistency & New-Enemy Mitigation**:
  - **`SpiceDB`**: Every write returns a **`ZedToken`** (Zanzibar zookie analogue). Callers choose per-request consistency: fast cached reads, `at_least_as_fresh` (closing the New-Enemy revocation window), exact snapshot, or fully consistent.
  - **`OpenFGA`** (as of Nov 2026): Explicitly does **not** yet implement zookie tokens—offering only `minimize_latency` (with configurable cache staleness) or `higher_consistency` (bypassing cache to DB).
  - **`Permify`**: Implements `Snap Tokens` centered on PostgreSQL, baking ABAC attributes/rules directly into its schema.
- **Scale, Datastores & Precomputed Indexes**:
  - **`SpiceDB`**: Runs a consistent-hash cluster ring over **CockroachDB, Google Spanner, PostgreSQL, or MySQL**, exposes `LookupResources` / `LookupSubjects` + a streaming **`Watch API`**, and pairs with **`AuthZed Materialize`** (Leopard-inspired precomputed index) for huge lists and RAG filtering. AuthZed publishes **1M checks/sec on 100B relationships** (vendor benchmark).
  - **`OpenFGA`**: Runs simpler stateless servers over one SQL database; `ListObjects` caps at **1,000 results or 3 seconds** by default with no streaming Watch API, but shines with **contextual tuples** (ephemeral request-time facts from API gateways).
- **Dynamic Conditions (`Caveats`)**:
  - `SpiceDB` attaches **CEL caveats** to relationships and returns a 3rd tri-state answer (`CONDITIONAL` listing missing context fields), whereas `OpenFGA` returns an error when caveat context is omitted.

## Design Trade-Offs & Failure Modes

- **Operational Simplicity vs. Revocation Correctness**: `OpenFGA` is simpler to operate for small/medium apps without strict New-Enemy revocation requirements; `SpiceDB` requires consistent-hash cluster ops (or CockroachDB/Spanner) to unlock full Zanzibar guarantees and `Watch API` search-index sync.
- **Permission-Filtered Search Bottleneck**: Neither engine should execute unbounded live graph walks for search/RAG over millions of documents—feed `SpiceDB`'s `Watch API` into a search index or `AuthZed Materialize`.

## Cross-Platform, Wasm & Android Implications

- Both expose gRPC/HTTP APIs consumed by Rust, Go, TypeScript, and mobile clients; `ZedToken`s are opaque strings easy to store alongside document metadata in local-first/edge caches.

## Concrete Relevance to `developing-today/code`

- **Authorization Layer (`super`, `launchpad`, `id`)**: Standardize on **[`SpiceDB` + `ZedToken` + `Watch API` + CEL caveats](spicedb-zedtoken-cockroachdb-rebac-for-super.md)** (backed by Postgres locally / CockroachDB or Spanner in production) to guarantee fail-closed revocation and permission-aware search.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Apache-2.0 licenses for `SpiceDB`/`OpenFGA`, `SpiceDB` `ZedToken` modes, `Watch API`, `CONDITIONAL` caveat response, CockroachDB/Spanner/Postgres/MySQL support, `AuthZed Materialize` (Leopard-inspired), `OpenFGA` lack of zookies (as of Nov 2026), `ListObjects` 1,000-result/3s default cap, contextual tuples, and `Permify` `Snap Tokens` on Postgres are verified from `authzed.com/docs`, `authzed.com/blog`, and `tryspicedb.com/spicedb-vs-openfga` (reviewed Nov 2026).
- **Vendor Claim**: `SpiceDB`'s 1M checks/sec on 100B relationships is an AuthZed-published benchmark and depends heavily on schema and consistency mode.

## Primary Citations

- [AuthZed Docs — Google Zanzibar Concepts, `ZedToken`, `LookupResources` & Schema Language](https://authzed.com/docs/spicedb/concepts/zanzibar)
- [SpiceDB vs. `OpenFGA`: Detailed Comparison (Last Reviewed Nov 2026)](https://tryspicedb.com/spicedb-vs-openfga)
- [AuthZed Blog — Zanzibar Implementations Scorecard (`SpiceDB`, `Permify`, Datastores & `Materialize`)](https://authzed.com/blog/zanzibar-implementations)
