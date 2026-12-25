# Google Zanzibar, AuthZed / SpiceDB & Spanner-Style ReBAC Authorization

- **Status:** `Deep Research Complete`
- **Category:** `software-tool`
- **Lane:** `lane-4` (`databases-authz-infra`)
- **Tracking Issue(s):** `#20785`, `#18437`, `#27686`, `#3401`
- **Related Entries:** [`cockroachdb-spanner.md`](cockroachdb-spanner.md), [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md), [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md), [`cozystack-talos-kubernetes.md`](cozystack-talos-kubernetes.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

**Relationship-Based Access Control (ReBAC)** models authorization decisions as graph reachability queries over stored entity-to-entity relationships (relation tuples) rather than static role matrices (RBAC) or isolated attribute predicates (ABAC). The canonical modern blueprint is **Google Zanzibar** (Pang et al., USENIX ATC 2019), Google's globally distributed authorization system backing Drive, YouTube, Calendar, Maps, and Cloud.

Because Google never open-sourced Zanzibar, an ecosystem of Zanzibar-derived engines emerged. As of late 2026, **SpiceDB** (Apache-2.0, created by **AuthZed**) is the closest open-source and commercially supported implementation of the full Zanzibar specification, alongside **OpenFGA** (CNCF incubating, Okta-maintained), **Permify** (acquired by FusionAuth in 2025, AGPL-3.0), and **Ory Keto**.

## 2. Architecture, Mechanics & Specification

### 2.1 Core Zanzibar Data Model & APIs

- **Relation Tuples**: Fine-grained authorization facts stored as `(object, relation, user/userset)` tuples — e.g., `doc:readme#owner@user:10`, `group:eng#member@user:11`, or indirect usersets (`doc:readme#viewer@group:eng#member`).
- **Userset Rewrites**: Namespace schemas compose permissions via set algebra: union (`+`), intersection (`&`), exclusion (`-`), and tuple-to-userset traversal (e.g., inheriting document permissions from a parent folder).
- **Primary APIs**: `Check` (boolean reachability), `Expand` (tree of authorized subjects), `Read` (tuple lookup), `Write` (atomic tuple mutations), and `Watch` (change-data-capture stream so external search indexes and caches stay synchronized).

### 2.2 Consistency Tokens ("Zookies" / `ZedToken`) & the New Enemy Problem

- **The New Enemy Problem**: A classic revocation race in distributed authorization. Alice revokes Bob's access to a document, then adds sensitive new content. If Bob's subsequent read hits a stale permission cache/replica from before the revocation while reading the fresh content, Bob sees content written _after_ he was removed.
- **Zookies (Zanzibar) / ZedTokens (SpiceDB)**: An opaque token encoding a globally meaningful datastore snapshot timestamp returned on `WriteRelationships`, `DeleteRelationships`, or `CheckPermission`.
- **Client Lifecycle**: On content mutation, the application checks permission (or writes relationships), receives a `ZedToken`, and **persists that token atomically in the same database transaction as the content write**. Subsequent reads pass `at_least_as_fresh(token)` so authorization is guaranteed to evaluate at a snapshot at least as recent as the content/revocation event.
- **SpiceDB Consistency Modes**:
  1. `minimize_latency` (default; quantizes snapshot timestamps into a configurable window — default 5 seconds — to maximize cache hit rates).
  2. `at_least_as_fresh(ZedToken)` (prevents the New Enemy problem while still allowing cache hits on any snapshot $\ge$ token).
  3. `at_exact_snapshot(ZedToken)` (deterministic point-in-time evaluation).
  4. `fully_consistent` (bypasses quantization cache, reads latest committed snapshot).

### 2.3 Scale, Indexing & Distributed Caching

- **Consistent-Hash Sub-Problem Dispatch**: Check evaluation recursively decomposes userset expressions into sub-problems routed across SpiceDB/Zanzibar nodes via consistent hashing so hot intermediate checks are cached once cluster-wide (request hedging mitigates stragglers).
- **Leopard Index (Zanzibar) / AuthZed Materialize**: Deeply nested group hierarchies trigger expensive recursive pointer chasing. Zanzibar precomputes group-to-group and member-to-group reachability sets in a specialized index (**Leopard**, reporting median `< 150 µs` per query in the 2019 USENIX paper); AuthZed Materialize provides an analogous precomputed index for SpiceDB.
- **Backing Datastores**: Zanzibar relies on **Google Spanner** for external consistency. SpiceDB supports **Google Cloud Spanner**, **CockroachDB**, **PostgreSQL**, and **MySQL** (engineering MVCC revision tracking on datastores that lack TrueTime).
- **Beyond the Paper (SpiceDB Extensions)**: Human-readable schema DSL, **Caveats** (CEL-like runtime conditional predicates bridging ReBAC and ABAC), relationship expiration TTLs, and reverse lookups (`LookupResources`, `LookupSubjects`).

### 2.4 Performance & Benchmarks (Verified vs. Vendor Claims)

- **Verified academic benchmark (Zanzibar, USENIX ATC 2019, Dec 2018 production snapshot)**: Served trillions of tuples and >10M requests/sec globally with 95th-percentile check latency `< 10 ms` and Leopard median `< 150 µs`.
- **Vendor benchmark claim (AuthZed / SpiceDB)**: Published load tests report **1,000,000 permission checks/sec** over **100 billion relationships** at **5.76 ms p95 latency** (treat as a vendor-run benchmark; real-world latency depends heavily on datastore choice, quantization window, and graph fan-out).

### 2.5 Cross-Platform, Edge/Wasm & Local-First Implications

- Zanzibar/SpiceDB assumes a **centralized, strongly consistent datastore** (Spanner, CockroachDB, or primary PostgreSQL). It does **not** run natively inside disconnected mobile/Wasm clients or Cloudflare Workers without an RPC hop to a regional cluster.
- For offline-first or edge-local systems, Zanzibar-style evaluation must either: (a) run at the authoritative origin/hub and mint short-lived scoped capability tokens (UCAN/OCAP leases) for edge/offline nodes, or (b) materialize bounded per-tenant authorization snapshots with explicit staleness markers.

## 3. State of the Art, Trade-Offs & Failure Modes

### Contender Comparison (Verified Late 2026)

| Engine                | License / Governance                     | Consistency Tokens (New Enemy)           | Watch Stream | Datastores                              |
| --------------------- | ---------------------------------------- | ---------------------------------------- | ------------ | --------------------------------------- |
| **SpiceDB (AuthZed)** | Apache-2.0 (commercial Enterprise/Cloud) | Yes (`ZedToken`, 4 modes)                | Yes          | Spanner, CockroachDB, PostgreSQL, MySQL |
| **OpenFGA**           | Apache-2.0 (CNCF Incubating, Okta)       | No (dropped by design per Sep 2026 docs) | Polling only | PostgreSQL, MySQL, SQLite               |
| **Permify**           | AGPL-3.0 (FusionAuth, acquired 2025)     | Yes (snapshot tokens)                    | Yes          | PostgreSQL                              |
| **Ory Keto**          | Apache-2.0                               | Designed, not shipped                    | Limited      | PostgreSQL, MySQL, CockroachDB, SQLite  |

### Key Trade-Offs & Verified Failure Modes

1. **Stale Default Checks (`minimize_latency`)**: Passing no `ZedToken` defaults to the quantization window (e.g., 5 s in SpiceDB), re-introducing the New Enemy window for recently revoked users unless applications diligently persist and pass per-resource tokens.
2. **Global Token Anti-Pattern**: Storing a single global `ZedToken` across all resources destroys cache hit rates (forcing near-`fully_consistent` reads); tokens must be scoped per resource/aggregate.
3. **Dual-Write Divergence**: Because SpiceDB lives outside the primary application database, failing to write authorization tuples and application rows atomically (or lacking an outbox/reconciliation worker) leaves orphaned permissions or inaccessible resources.
4. **Reverse-Lookup Fan-Out (`LookupResources`)**: Listing "all documents user X can view" across millions of objects is fundamentally harder than `Check(user, doc)` and can saturate database I/O without Materialize/Leopard or search-index synchronization via `Watch`.

## 4. Related Entities for Recursive Discovery

- [`cockroachdb-spanner.md`](cockroachdb-spanner.md) — Strongly consistent distributed SQL datastores underpinning Zanzibar and SpiceDB.
- [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md) — Supernode fan-out, graph traversal latency, and precomputed index trade-offs.
- [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md) — Fail-closed tenant isolation and capability boundaries.
- **Queued for future Lane 4 research**: `openfga-cncf`, `postgresql-rls-vs-rebac`, `ucan-ocap-vs-rebac`, `cel-common-expression-language`.

## 5. Primary Citations & Links

- AuthZed / SpiceDB vs Zanzibar, OpenFGA, and Permify Analysis (reviewed Nov 2026): https://tryspicedb.com/closest-commercial-google-zanzibar-implementation
- Zookies, ZedTokens & the New Enemy Problem Lifecycle (Dec 2026): https://vertexfrontier.com/what-are-zookies-zanzibar-consistency-tokens/
- Zanzibar Paper Architecture & Leopard Index Synthesis (Pang et al., USENIX ATC 2019; reviewed Dec 2026): https://geekypad.com/system-design/airbnb-himeji-centralized-rebac-authorization/

## Supplemental: Relevance to `developing-today/code`

- **`id` Authorization & Capabilities (`doc/living/id-research-triage/auth-01..03`, `caps-01..05`)**: `id` uses signed records, capability leases, and local trust-view admission for decentralized peers. Where centralized/hosted hubs (Cloudflare Workers / Super / Fleet) mediate multi-tenant rooms, namespaces, or delegations, Zanzibar's **ZedToken / New Enemy pattern** is directly applicable: pair every room/namespace ACL revocation with a monotonic epoch/watermark stored atomically alongside content writes (mirroring the fail-closed `league_optout_watermarks` pattern already used in M2b).
- **PostgreSQL RLS Gap (`#24669`, `#24834`–`#24838`)**: The repo's PostgreSQL RLS audit (`doc/20261213070222_audit_postgresql-rls-multi-tenant/`) found 66 tables with zero RLS policies and `service_role`-only access. Evaluating SpiceDB (for cross-service ReBAC) vs. PostgreSQL RLS (for single-DB tenant isolation) clarifies which layer owns authorization invariants.
- **Actionable Idea**: Adopt an explicit per-resource consistency watermark ("mini-zookie") in `id` hosted-worker/D1 mutations so cached read replicas or edge caches cannot serve post-revocation content to a newly removed member.
