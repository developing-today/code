# SpiceDB Materialize, Zanzibar Leopard Indexing & Precomputed Permission Graphs

- **Slug**: `spicedb-materialize-leopard-precomputed-authz`
- **Category**: `software-tools`
- **Lane**: `lane-4` (`databases-authz-infra`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Authorization CDC Watch Streams & Edge Projections](../topics-concepts/authz-cdc-watch-streams-edge-projection.md)
  - [Google Cloud Spanner Graph & ISO GQL Architecture](../topics-concepts/google-spanner-graph-iso-gql-39075-architecture.md)
  - [Security, Fail-Closed Isolation & Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)

## 1. Executive Summary

Evaluating Relationship-Based Access Control (**ReBAC**) queries over deeply nested group hierarchies or filtering large search result sets (`LookupResources` / `LookupSubjects`) is the hardest scaling bottleneck in Zanzibar-derived authorization systems. Demand-driven caches fail on cold queries and suffer broad invalidation storms when a nested group membership changes.

In **September 2026**, AuthZed brought **AuthZed Materialize** to General Availability for AuthZed Dedicated ([AuthZed September 2026 Release](https://authzed.com/changelog/september-2026-release)), adapting the **Leopard** precomputation index from Google's 2019 Zanzibar paper ([USENIX ATC '19 Zanzibar Paper](https://www.usenix.org/system/files/atc19-pang.pdf)) into a materialized-view engine for SpiceDB. Materialize continuously computes **permission sets** ahead of time so SpiceDB's `CheckPermission`, `CheckBulkPermissions`, `LookupResources`, and `LookupSubjects` can be answered in constant/indexed time—or streamed directly into an application's relational database or search index.

## 2. How Precomputed Permission Stores Work

### Google Zanzibar Leopard vs. AuthZed Materialize vs. Dynamic Transitive Closure

1. **Google Zanzibar Leopard**: Represents named group/permission sets using flattened `(T, s, e)` tuples (tree-to-set and set-to-element reachability) built from periodic snapshots plus incremental changelog deltas ([Zanzibar ATC '19](https://www.usenix.org/system/files/atc19-pang.pdf)).
2. **AuthZed Materialize Architecture** ([AuthZed Materialize Overview](https://authzed.com/docs/materialize/getting-started/overview), [Precomputed Permissions Guide](https://authzed.com/learn/precomputed-permissions-scaling-authorization)):
   - **Snapshotter**: Periodically captures consistent snapshots of schema + relationships.
   - **Offline Hydrator**: Computes permission sets for configured _Watched Permissions_ from snapshots.
   - **Event Processor & Online Hydrator**: Backfills and streams incremental relationship changes to keep permission sets current without waiting for demand.
   - **Accelerated Queries**: SpiceDB transparently dispatches eligible `CheckPermission`, `CheckBulkPermissions`, `LookupResources`, and `LookupSubjects` calls to Materialize without application code changes.
   - **Downstream Sync APIs**: Exposes `WatchPermissionSets`, `LookupPermissionSets`, and `DownloadPermissionSets` so applications can replicate flattened permission sets directly into PostgreSQL/SQLite tables or search engines for single-query filtered joins.
3. **Academic Alternative — Support-Vertex Dynamic Closure (Dynaclo, 2026)**: Recent research ([ICACT 2026 — Efficient Indexing for Zanzibar](https://icact.org/upload/2026/0076/20260076_finalpaper.pdf)) replaces snapshot-based Leopard flattening with forward/backward reachability HashSets (`R+(v)`, `R-(v)`) anchored on support vertices, aiming for `O(1)` reachability checks without Leopard's snapshot lag at the cost of write-queue serialization.

## 3. Verified Constraints & Failure Modes

Per AuthZed's official Materialize documentation ([Precomputed Permissions](https://authzed.com/learn/precomputed-permissions-scaling-authorization)):

1. **Explicit Schema Restrictions**: While **caveats**, **wildcard subject types**, and **`.all` intersections** may exist elsewhere in a SpiceDB schema, they **cannot appear on the evaluation path of a configured Materialize permission**, and **expiring relationships are not supported**. Schemas relying on contextual ABAC caveats must split static structural reachability (precomputable) from dynamic attribute checks (evaluated at request time).
2. **Replication Lag vs. New Enemy Problem**: Any asynchronous precomputed view (or downstream DB projection via `WatchPermissionSets`) introduces bounded staleness relative to the primary relationship datastore. High-sensitivity revocations still require `ZedToken` (`at_least_as_fresh`) consistency enforcement or falling back to live graph evaluation when a client presents a newer token.
3. **Operational Security Hygiene**: AuthZed's September 2026 changelog also highlights a real-world SpiceDB failure mode fixed in **v1.56.2**—passing datastore connection strings as CLI arguments rather than environment variables could leak credentials into OpenTelemetry traces ([AuthZed September 2026 Release](https://authzed.com/changelog/september-2026-release)). Always pass database DSNs via environment variables or secret files.

## 4. Pattern Comparison for Search & List Filtering

| Strategy                                       | Read Latency (p99)        | Source of Truth                   | Caveat / Dynamic ABAC Support                  | Best Fit                                                   |
| ---------------------------------------------- | ------------------------- | --------------------------------- | ---------------------------------------------- | ---------------------------------------------------------- |
| **Post-Filter `CheckBulkPermissions`**         | Linear in candidate count | Single (SpiceDB)                  | Full                                           | Small result sets (< 100 items)                            |
| **Materialize Accelerated Queries**            | Bounded / sub-10ms        | Single (SpiceDB + Materialize)    | Static path only (no caveats on watched path)  | High-scale `LookupResources` / deeply nested groups        |
| **`WatchPermissionSets` → App SQLite/PG Join** | Single local SQL join     | Primary SpiceDB + projected table | Static structural filter + SQL/app caveat pass | Edge/Cloudflare Workers (`id`, `Super`) & full-text search |

## 5. Cross-Platform, Wasm & Edge Implications

- **Edge Projection Without Round-Trips**: Cloudflare Workers and local-first mobile apps cannot afford 30–100 ms cross-region gRPC hops to a central SpiceDB cluster on every list query. Consuming a watch stream (`WatchPermissionSets` or equivalent CDC feed) to project flattened `(subject, permission, resource_set)` tuples into **Turso/D1/SQLite** enables sub-millisecond local authorization joins while keeping SpiceDB/ReBAC as the single authoritative policy writer.
- **Offline Fail-Closed Bounds**: Pair projected edge permission tables with monotonic revision tokens (ZedToken/Lamport clock) so offline clients never serve stale revoked permissions beyond a bounded TTL (see [Security, Fail-Closed Isolation & Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)).

## 6. Concrete Relevance to `developing-today/code`

- **Split Static Reachability from Dynamic Caveats**: In `id` and `Super` authorization schemas, separate structural group/org membership (precomputable, cacheable, projectable to edge SQLite) from dynamic request-time checks (time windows, IP/jurisdiction, subscription state).
- **Trace Redaction Guardrail**: Enforce environment-variable-only DSN injection (never CLI flags) across all SpiceDB/database services on `Fleet`, echoing the SpiceDB v1.56.2 advisory.
- **Self-Hosted Materialized View Option**: Because AuthZed Materialize is currently a managed offering for AuthZed Dedicated, self-hosted `Fleet` deployments can replicate the same architectural pattern using SpiceDB's open-source `Watch` API feeding a dedicated projection worker into PostgreSQL/Turso.

## 7. Primary Citations

- AuthZed Learn, [Precomputed Permissions: How to Scale Authorization (Materialize & Schema Constraints)](https://authzed.com/learn/precomputed-permissions-scaling-authorization)
- AuthZed Docs, [What is Materialize? (Hydrators, Event Processor, Snapshotter & APIs)](https://authzed.com/docs/materialize/getting-started/overview)
- AuthZed Changelog (Sep 17, 2026), [AuthZed September 2026 Release — Materialize GA & SpiceDB v1.56.2 Fix](https://authzed.com/changelog/september-2026-release)
- Pang et al. (Google, USENIX ATC '19), [Zanzibar: Google's Consistent, Global Authorization System (Leopard Index)](https://www.usenix.org/system/files/atc19-pang.pdf)
- ICACT 2026, [Efficient Indexing for Google Zanzibar Based Authorization Systems (Dynaclo)](https://icact.org/upload/2026/0076/20260076_finalpaper.pdf)
