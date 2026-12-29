---
slug: google-zanzibar-zookie-leopard-new-enemy
title: "Google Zanzibar: Zookies, Leopard Index & the New Enemy Problem"
category: topics-concepts
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - authz-cdc-watch-streams-edge-projection.md
  - authz-check-latency-budgets-edge-caching.md
  - ../software-tools/cockroachdb-multi-region-pebble-survival-goals.md
  - ../STATUS-lane4-b010.md
---

# Google Zanzibar: Zookies, Leopard Index & the New Enemy Problem

## Executive Summary

Google's **Zanzibar** (Pang et al., USENIX ATC '19) established the modern **Relationship-Based Access Control (ReBAC)** blueprint powering SpiceDB, OpenFGA, and Permify. By normalizing heterogeneous application permissions into a single relation-tuple graph (`object#relation@user`) stored over an externally consistent database (Spanner), Zanzibar served **>2 trillion ACLs** at **~4.2M Check QPS** and **~8.2M Read QPS**, answering **>95% of checks in `< 10 ms`** with **>99.999% availability** over three years. Its two enduring engineering lessons for **`id`** and **`Fleet`** are **Zookies** (opaque causal consistency tokens that defeat the "new enemy" problem without forcing global linearizable reads on every request) and the **Leopard** denormalized group index (reducing deep transitive group checks to `< 150 us` median).

## Architecture, History & Evolution

1. **Why Unified Authorization Emerged (Pre-2019 -> 2026)**:
   - Before Zanzibar, Google products (Drive, Docs, YouTube, Calendar, Photos) each maintained bespoke ACL silos, making cross-app embedding (e.g., a Drive file embedded in a Calendar invite) brittle and inconsistent.
   - Zanzibar unified permissions into a global, multi-tenant RPC service (`Check`, `Read`, `Expand`, `Write`, `Watch`) backed by replicated `aclserver` clusters, per-namespace schema configs, Spanner tuple/changelog storage, and specialized indexing (`Leopard`).
2. **Post-2019 Open-Source Lineage**:
   - Open-source Zanzibar descendants (`SpiceDB` with `ZedTokens`, `OpenFGA`, `Keto`) adapted Zanzibar's APIs to non-Spanner datastores (PostgreSQL, CockroachDB, MySQL), substituting MVCC transaction IDs or Hybrid Logical Clocks (HLCs) for Google Spanner's TrueTime hardware clocks.

## Mechanics, Protocols & State Models

### Relation Tuples & Userset Rewrite Algebra

- **Data Model**: Every permission fact is a relation tuple `<namespace>:<object_id>#<relation>@<user>` (where `<user>` is either a concrete user ID or an indirect userset `<object>#<relation>`).
- **Namespace Configuration**: Declarative userset rewrite rules compose permissions using set algebra (`this`, `computed_userset`, `tuple_to_userset`, `union`, `intersection`, `exclusion`), enabling folder inheritance (`parent#viewer`) and role hierarchy (`owner` implies `editor` implies `viewer`).
- **Optimistic Concurrency on Writes**: Read-modify-write ACL updates read a per-object `"lock"` tuple alongside existing tuples and commit conditionally only if the lock tuple is untouched, retrying on conflict.

### The "New Enemy" Problem & Zookie Protocol

Without causal ordering between ACL revocations and content edits across distributed replicas or caches, two failure modes arise:

1. **Stale ACL Applied to New Content**: Alice removes Bob from a shared folder (ACL write `T1`), then uploads a confidential document (content write `T2 > T1`). If Bob's `Check` evaluates against a replica snapshot `< T1`, Bob reads content written _after_ his revocation.
2. **Reordered ACL Updates**: Alice revokes Bob and then re-grants a narrower role; a replica observing out-of-order updates violates user intent.

**How Zookies Solve It**:

- Before saving a content modification, the application performs a content-change ACL check; Zanzibar returns an opaque **Zookie** encoding a global snapshot timestamp guaranteed `>=` all prior ACL writes.
- The application stores the Zookie atomically alongside the content metadata and passes that Zookie on subsequent `Check`/`Read`/`Expand` calls as a **minimum snapshot-freshness floor** (`snapshot >= zookie`).
- **Adaptive Default Staleness**: When no Zookie is supplied, Zanzibar avoids cross-region round trips by computing an adaptive default staleness bound using a binomial proportion confidence interval and two-proportion z-test over Spanner out-of-zone read hints—optimizing latency while never violating explicit Zookies.

### Leopard Index & Watch Streams

- **Leopard**: Evaluates large, deeply nested group hierarchies (e.g., transitive Google Groups) by pre-computing flattened `GROUP2GROUP` and `MEMBER2GROUP` skip-lists in memory and tailing incremental Spanner changelogs. `Check` reduces deep graph traversal to a constant-time set intersection between an object's indirect groups and a user's transitive group set (`< 150 us` median, `< 1 ms` p99 in Google's 7-day production trace).
- **Watch API & Heartbeat Zookies**: Consumers subscribe to ordered tuple mutations via `Watch`; Zanzibar periodically emits a **heartbeat zookie** so disconnected watchers can resume exactly where they left off without missing revocations.

## Benchmarks, Performance & Sizing Trade-Offs

| Metric / Mechanism           | Zanzibar Production Paper (USENIX ATC '19)                    | TrueTime-Free MVCC / HLC Equivalent (`SpiceDB` / `id`)                                | Design Implication                                     |
| ---------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| Stored Scale                 | `> 2 trillion` relation tuples                                | Millions–billions per CockroachDB/Postgres cluster                                    | Partition by tenant/namespace early                    |
| Throughput & Availability    | `~4.2M` Check QPS, `~8.2M` Read QPS, `> 99.999%` avail (3 yr) | Scales horizontally via stateless `aclserver` replicas                                | Cache hot sub-expressions with Zookie-bounded TTLs     |
| End-to-End Check Latency     | `> 95%` under `10 ms`                                         | `< 5–15 ms` regional; `< 1 ms` with edge cache                                        | Avoid synchronous cross-region Check on hot read paths |
| Deep Group Check (`Leopard`) | `< 150 us` median, `< 1 ms` p99                               | Incremental materialized closure / `SpiceDB Materialize`                              | Required once group nesting exceeds 4–5 hops           |
| Consistency Token            | Spanner TrueTime Zookie                                       | CockroachDB HLC timestamp / Postgres MVCC `xid` / CRDT causal vector (`at_least_rev`) | Never drop causal token when saving new content        |

## Design Trade-Offs & Failure Modes

- **Missing Zookie Propagation (Silent New-Enemy Regression)**: The most common production bug in Zanzibar adopters is storing a Zookie/ZedToken on the _ACL write_ but forgetting to persist and forward it on the _content write/read_ path, silently reverting to stale default snapshots.
- **Hot-Spot Amplification ("Celebrity" Objects)**: A single public document or global group checked millions of times per second can hammer one replica shard. Zanzibar mitigates this with **request hedging**, **consistent-hashing dispatch** across `aclserver` nodes, and **in-flight deduplication (lock tables)** so concurrent identical checks collapse into one storage read.
- **Config Skew Across Replicas**: Because `aclserver` nodes continuously reload namespace schemas from changelogs, two servers in the same cluster may briefly hold different schema versions during rollouts; every `Check` must pin a single config timestamp across fan-out sub-requests.
- **Leopard Memory & Rebuild Lag**: Pre-computed transitive closures trade write amplification and RAM for sub-millisecond reads; if a changelog watcher falls behind, Leopard must signal staleness rather than serving silently outdated group memberships.

## Cross-Platform, Wasm & Android Implications

- **Local-First & Offline Clients (Android / Browser Wasm)**: Zanzibar assumes online connectivity to a globally consistent backing store—impossible when an Android or Wasm `id` client works offline. To preserve New-Enemy semantics without Spanner TrueTime, local-first clients must replace wall-clock Zookies with **causal revision vectors (`at_least_rev`)** embedded in CRDT/document commit headers: a node refuses to evaluate a permission check for document version `V` until its local ACL/membership log has synced at least the causal ancestors referenced by `V`'s `at_least_rev` token.
- **Edge & Client Caching**: In Wasm/Android apps, caching `Check` results safely requires keying cache entries by `(object, relation, user, min_zookie_rev)` and invalidating via `Watch` / CDC streams (`heartbeat zookie`) upon reconnection.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id`**: Implement lightweight `at_least_rev` causal tokens (modeled on Zanzibar Zookies and `SpiceDB` ZedTokens) stored atomically in every `id` document/collection header so `id`'s local-first sync and `iroh-blobs` `EventMask` checks never evaluate newly written content against a pre-revocation membership snapshot.
- **`Fleet`**: Pair `CockroachDB` HLC timestamps (or `SpiceDB` ZedTokens + CDC watch streams) with consistent-hashed edge authz caches so `Fleet` multi-region APIs keep `p95 < 10 ms` without exposing New-Enemy windows during tenant role revocations.
- **`Super`**: Attach causal `at_least_rev` tokens to delegated agent tasks and workspace artifacts so a revoked tool or subagent cannot read newly emitted task outputs from a stale permission cache.
- **`Launchpad` & `Roc`**: Express team/project/arcade-bundle ownership (`org -> project -> build/cartridge`) as uniform relation tuples with explicit `Watch` invalidation for CDN/edge preview gateways.

## Epistemic Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - Zanzibar's data model (`object#relation@user`), userset rewrite rules, per-object lock tuple writes, Zookie protocol, adaptive default staleness (binomial proportion CI + two-proportion z-test), Watch heartbeat zookies, and Leopard index are documented directly in Pang et al., USENIX ATC '19 (`atc19-pang.pdf`).
  - The USENIX ATC '19 paper reports >2 trillion ACLs, >95% of checks under `10 ms`, >99.999% availability over 3 years, peak Check ~4.2M QPS, Read ~8.2M QPS, and Leopard median latency `< 150 us` (`< 1 ms` p99) over a 7-day production trace.
- **Vendor Claims**:
  - Third-party Zanzibar-inspired engines (e.g., AuthZed SpiceDB, OpenFGA) claim equivalent New-Enemy protection over standard SQL/CockroachDB backends via ZedTokens/MVCC snapshots.
- **Speculation / Design Recommendations**:
  - Mapping Zanzibar Zookies to TrueTime-free CRDT causal vectors (`at_least_rev`) for offline `id` peers is an architectural synthesis for `developing-today/code`, not part of Google's original online Spanner-backed Zanzibar design; exact overhead depends on causal-graph compaction in `id`.

## Related Catalog Entries

- [AuthZ CDC Watch Streams & Edge Projection](authz-cdc-watch-streams-edge-projection.md)
- [AuthZ Check Latency Budgets & Edge Caching](authz-check-latency-budgets-edge-caching.md)
- [CockroachDB Multi-Region Pebble & Survival Goals](../software-tools/cockroachdb-multi-region-pebble-survival-goals.md)
- [Lane 4 Batch 010 Status](../STATUS-lane4-b010.md)

## Primary Citations

- [USENIX ATC '19 — Pang et al., _Zanzibar: Google's Consistent, Global Authorization System_ (PDF)](https://www.usenix.org/system/files/atc19-pang.pdf)
- [AuthZed — The Google Zanzibar Paper (Annotated)](https://authzed.com/zanzibar)
- [Bhupesh Kumar — _Zanzibar: How Google Made Authorization One String_ (Sep 5, 2026)](https://www.bhupeshkumar.blog/blogs/google-zanzibar-authorization-explained)
- [Vertex Frontier — _What Are Zookies in Google Zanzibar? Consistency Tokens Explained_ (Dec 2026)](https://vertexfrontier.com/what-are-zookies-zanzibar-consistency-tokens/)
