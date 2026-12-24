# AuthZ Check Latency Budgets, `ZedToken` Propagation & Consistent-Hash Dispatch Caching

- **Status:** `Deep Research Complete (r2)`
- **Category:** `topic-concept`
- **Lane:** `lane-4 (databases-authz-infra)`
- **Tracking Issue(s):** `#20785`, `#27692`
- **Related Entries:** [`spicedb-materialize-precomputed-permissions.md`](../software-tools/spicedb-materialize-precomputed-permissions.md), [`distributed-sql-transaction-protocols-raft-paxos-hlc.md`](distributed-sql-transaction-protocols-raft-paxos-hlc.md), [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

Fine-grained Relationship-Based Access Control (ReBAC) systems modeled on Google Zanzibar (such as **SpiceDB / AuthZed**) sit on the hot path of every authorized read and write. Meeting a `< 10 ms` p95 authorization budget while preventing the **New Enemy Problem** (serving stale permissions after a revocation followed by a sensitive content edit) requires combining four mechanisms: **snapshot revision tokens (`ZedToken` / Zookies)**, **quantization windows**, **consistent-hash gRPC dispatch caching with request deduplication**, and optional **precomputation (`Materialize`)** for wide/deep graphs.

## 2. Architecture, Mechanics & Consistency Tiers

### 2.1 SpiceDB Consistency Modes & Latency Trade-Offs

SpiceDB exposes four per-request consistency modes so callers only pay datastore round-trip latency when causal freshness demands it ([AuthZed Consistency Docs](https://authzed.com/docs/spicedb/concepts/consistency)):

| Consistency Mode                 | Cache Usage                                      | New Enemy Protection                             | Typical Use Case                                          |
| :------------------------------- | :----------------------------------------------- | :----------------------------------------------- | :-------------------------------------------------------- |
| `minimize_latency` (API default) | Aggressive (quantized snapshot)                  | Vulnerable within quantization window            | High-volume read dashboards, public/low-risk views        |
| `at_least_as_fresh(ZedToken)`    | Conditional (hits cache if `cache_rev >= token`) | **Protected** when token is stored with resource | Standard production reads & read-after-write flows        |
| `at_exact_snapshot(ZedToken)`    | Deterministic historical snapshot                | Point-in-time reproducible                       | Audits, compliance replays, debugging                     |
| `fully_consistent`               | Bypassed (direct datastore read)                 | Maximum freshness                                | Security-critical admin revocations, billing/root actions |

### 2.2 Quantization Windows & `ZedToken` Lifecycle

- **Revision quantization**: SpiceDB rounds `minimize_latency` read timestamps to discrete buckets controlled by `--datastore-revision-quantization-interval` (default 5 seconds). Grouping concurrent requests onto the same quantized revision dramatically raises L1 cache hit rates ([AuthZed Consistency Docs](https://authzed.com/docs/spicedb/concepts/consistency)).
- **Storing `ZedToken` alongside domain state**: Every `WriteRelationships`, `DeleteRelationships`, `CheckPermission`, or `BulkCheckPermission` returns a `ZedToken` (recommended `varchar(1024)` if fixed-width). Applications persist the latest `ZedToken` on the protected resource row whenever the resource is created, edited, or has its permissions changed, and pass it back via `at_least_as_fresh` on subsequent checks — preventing the New Enemy Problem without forcing `fully_consistent` reads ([AuthZed Consistency Docs](https://authzed.com/docs/spicedb/concepts/consistency)).

### 2.3 Consistent-Hash gRPC Dispatch & Request Deduplication

- **Subproblem decomposition**: A single `CheckPermission` call over a nested folder/team hierarchy decomposes into smaller recursive subqueries. Rather than evaluating every subquery locally (which fragments L1 caches across pods), SpiceDB uses a **consistent hash ring** (`hashringReplicationFactor` virtual nodes and `spread` clockwise replicas) over gRPC subconnections to route identical subqueries to the same cluster node ([AuthZed Consistent Hash Load Balancing](https://authzed.com/blog/consistent-hash-load-balancing-grpc)).
- **Kubernetes discovery & deduplication**: On Kubernetes, SpiceDB discovers peers via `kuberesolver` (`--dispatch-upstream-addr=kubernetes:///spicedb.default:50053`, configured automatically by the SpiceDB Operator) rather than stale DNS ([AuthZed Performance Docs](https://authzed.com/docs/spicedb/ops/performance)). AuthZed reports that in-flight **request deduplication** on the dispatch cache can reduce total computed requests by up to **40%** under hot-key bursts ([How Caching Works in SpiceDB](https://authzed.com/blog/how-caching-works-in-spicedb)).
- **Wide arrows & `Materialize`**: For graphs with wide fan-out ("wide arrows") or heavy `LookupResources`/`LookupSubjects` queries, tuning `--dispatch-chunk-size` (default `100`) reduces RPC overhead at the cost of memory, and dispatching subqueries to **Materialize** (AuthZed's precomputation service) shifts traversal cost off the read hot path ([AuthZed Performance Docs](https://authzed.com/docs/spicedb/ops/performance)).

## 3. Failure Modes & Operational Gotchas

1. **Ignoring `ZedToken` on permission revocations**: Relying solely on `minimize_latency` leaves a revocation window equal to the quantization interval (e.g., 5 s), exposing newly written confidential content to recently removed users.
2. **DNS-based dispatch staleness**: Outside Kubernetes, SpiceDB dispatch relies on DNS resolution; stale DNS entries during autoscaling or node replacement cause uneven hash-ring distribution and cache misses ([AuthZed Performance Docs](https://authzed.com/docs/spicedb/ops/performance)).
3. **Over-using `fully_consistent`**: Setting `fully_consistent: true` on every API call bypasses the entire dispatch cache, multiplying datastore read load and pushing p95 check latency from ~1–4 ms (cached) to datastore RTT + graph traversal time.
4. **Cold-start schema cache**: Default lazy schema caching incurs a cold-start penalty on first access per definition; workloads with frequent schema changes can evaluate SpiceDB's experimental Watching Cache mode at higher memory cost ([AuthZed Performance Docs](https://authzed.com/docs/spicedb/ops/performance)).

## 4. Cross-Platform, Wasm & Android Implications

- **Cloudflare Workers / Edge**: Edge Workers should **not** blindly cache boolean allow/deny decisions in Cloudflare KV/Cache API without keying by `(subject, permission, resource, zed_token)` or bounding TTL to match acceptable revocation risk. Passing `ZedToken` in request metadata/ETags lets regional SpiceDB nodes serve `at_least_as_fresh` checks from their consistent-hash L1 cache in a single regional RPC.
- **Android / Offline clients**: Mobile clients cannot run full ReBAC evaluation offline without replicating the authorization graph. For offline-capable views, pair signed short-lived capability tokens (scoped to explicit resources) with server-side `at_least_as_fresh` revalidation on reconnect.

## 5. Evidence Quality & Source Separation

- **Verified facts**: The four SpiceDB consistency modes, `ZedToken` lifecycle and `varchar(1024)` recommendation, `--datastore-revision-quantization-interval`, consistent-hash gRPC dispatch with `kuberesolver`, `--dispatch-chunk-size=100`, and `Materialize` integration are directly verified in official AuthZed documentation and engineering posts.
- **Vendor-reported metrics**: The "up to 40% reduction in requests" from request deduplication is vendor-reported by AuthZed; community benchmark figures (e.g., ~1–4 ms `minimize_latency` vs. ~8–12 ms `fully_consistent`) are illustrative and depend heavily on datastore RTT (PostgreSQL vs. CockroachDB/Spanner) and graph depth.

## 6. Related Entities for Recursive Discovery

- [`spicedb-materialize-precomputed-permissions.md`](../software-tools/spicedb-materialize-precomputed-permissions.md) — Precomputing wide/deep ReBAC graphs with AuthZed Materialize.
- **Google Zanzibar Leopard Index** — Specialized reachability index for deep group-membership hierarchies.
- **OpenFGA Check Caching & Contextual Tuples** — Comparing OpenFGA's cache invalidation trade-offs against SpiceDB's revision-stamped dispatch cache.

## Supplemental: Relevance to `developing-today/code`

- **`id` & `Super` latency ladder (`#27692`)**: Storing a `zed_token` column on `id` resources/rooms lets normal reads stay on the `at_least_as_fresh` fast path (`< 5 ms` regional cache hit) while guaranteeing immediate revocation visibility whenever a room membership or document ACL changes.
- **`Fleet` Kubernetes deployment**: Deploy SpiceDB via the SpiceDB Operator so `kuberesolver`-backed consistent-hash dispatch on `:50053` is active out of the box without stale DNS routing.

## 7. Primary Citations & Links

- [Consistency — AuthZed / SpiceDB Docs](https://authzed.com/docs/spicedb/concepts/consistency)
- [Improving Performance — AuthZed / SpiceDB Docs](https://authzed.com/docs/spicedb/ops/performance)
- [Consistent Hash Load Balancing for gRPC — AuthZed Engineering](https://authzed.com/blog/consistent-hash-load-balancing-grpc)
- [How Caching Works in SpiceDB — AuthZed Engineering](https://authzed.com/blog/how-caching-works-in-spicedb)
