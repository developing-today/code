---
slug: spicedb-authzed-spanner-rebac-consistency
title: "SpiceDB (AuthZed): Zanzibar ReBAC Consistency, ZedTokens, Caveats, and Spanner/CockroachDB Backends"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - spicedb-kubernetes-operator-migrations.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
  - ../topics-concepts/graph-sharding-100m-to-1b.md
---

# SpiceDB (AuthZed): Zanzibar ReBAC Consistency, ZedTokens, Caveats, and Spanner/CockroachDB Backends

## Summary

**SpiceDB** (open-source, Apache-2.0, by AuthZed) is the most faithful open-source implementation of Google's **Zanzibar** paper, providing a distributed parallel permission-graph engine over pluggable datastores (**Google Spanner**, **CockroachDB**, **PostgreSQL**, **MySQL**, and in-memory). Its defining guarantees are per-request tunable consistency via **ZedTokens** (preventing the **New Enemy Problem**), CEL-based **Caveats** attached directly to relationships for hybrid ReBAC+ABAC, and Day-2 Kubernetes lifecycle automation via the **[SpiceDB Operator](spicedb-kubernetes-operator-migrations.md)**.

## Architecture & Evolution

- **Zanzibar Graph Evaluation & Pluggable Storage**: SpiceDB stores relationship tuples (`object#relation@subject`) in a strongly consistent datastore (Spanner or CockroachDB for global multi-region deployments; PostgreSQL/MySQL for single-region stacks) and fans out recursive graph checks across a consistent-hashed dispatch cluster with memoized subproblem caches.
- **Preventing the New Enemy Problem (ZedTokens)**: When a permission is revoked and a resource is simultaneously modified, naive caches can serve a stale allow decision against the new content. SpiceDB returns an opaque **ZedToken** (encoding a datastore revision/timestamp) on every write; callers store that token alongside the resource and pass `at_least_as_fresh` on `CheckPermission` calls, forcing evaluation at a snapshot no older than the revocation while still allowing cached reads for older tokens.
- **Schema Modeling — Caveats vs. Permify ABAC**: SpiceDB models core authorization as typed relationship graphs (`SpiceDB Schema`, CI-validated via `zed validate`) and layers dynamic contextual checks via **Caveats** (Google CEL expressions bound to specific tuples—e.g., IP range, time window, or jurisdiction tag). By contrast, engines like Permify bake ABAC attributes and rules directly into the schema alongside Snap Tokens on PostgreSQL.
- **Operations & Ecosystem**: Exposes gRPC and HTTP/JSON APIs, official SDKs (Go, Java, Node.js, Python, Ruby), Prometheus metrics, `pprof`, OpenTelemetry tracing, and the official **SpiceDB Kubernetes Operator** (`SpiceDBCluster` CRD) for zero-downtime datastore migrations and automated release-channel rollouts.

## Design Trade-Offs & Failure Modes

- **ZedToken Plumbing Discipline**: New Enemy protection only holds if the application consistently persists and forwards ZedTokens on resource mutations. Using `minimize_latency` everywhere reintroduces stale-read windows; using `fully_consistent` everywhere defeats dispatch caching and spikes datastore read latency.
- **Deep / Cyclic Graph Amplification**: Unbounded nested group hierarchies or wildcard lookups (`LookupResources` on millions of objects) can trigger fan-out latency spikes unless schema depth is bounded and hot subgraphs are cached.
- **Operational Footprint vs. Embedded Policy**: Running SpiceDB + CockroachDB/Spanner + Kubernetes Operator is justified for multi-tenant SaaS or multi-service platforms (`fleet`, `super`, `atlas`), whereas single-node or edge-only apps may start with embedded SQLite/Turso RLS or local policy evaluation until cross-service sharing graphs emerge.

## Cross-Platform, Wasm & Android Implications

- SpiceDB is a server-side Go service; Android, browser, and Cloudflare Worker clients call SpiceDB indirectly through an API gateway/BFF over gRPC or HTTP/JSON—never exposing raw tuple-write privileges directly to untrusted clients.

## Concrete Relevance to `developing-today/code`

- **`fleet` / `super` / `atlas` Multi-Tenant AuthZ**: SpiceDB's `at_least_as_fresh` ZedTokens and CEL Caveats map cleanly to [Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md) (e.g., attaching region/jurisdiction caveats to access grants and verifying schema invariants in CI via `zed validate`).
- **Kubernetes / Bare-Metal Stack**: The official `SpiceDBCluster` operator runs cleanly on Talos/Cozystack Kubernetes clusters backed by PostgreSQL or CockroachDB.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Apache-2.0 open-source license, pluggable Spanner/CockroachDB/PostgreSQL/MySQL datastores, ZedTokens for New Enemy prevention, CEL Caveats vs. Permify Snap Tokens/schema ABAC, `zed validate`, and the Kubernetes `SpiceDBCluster` Operator are documented in official AuthZed/SpiceDB docs.
- **Vendor Claims**: Production scale references (Reddit Ads, Netflix identity ABAC, AI product authz) are AuthZed's published case-study highlights.

## Primary Citations

- [SpiceDB Official Overview & Architecture (AuthZed)](https://authzed.com/spicedb)
- [Zanzibar Implementations Comparison (SpiceDB vs. Permify)](https://authzed.com/blog/zanzibar-implementations)
