# Research Supplement: Scaling Memcache at Facebook -- Leases, Gutter Failover & Regional Pools (NSDI 2013)

- **Batch**: `21513-b135` (`code-producer-seat`)
- **Track / Cells**: Track A (`A178`-`A180`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes look-aside cache concurrency control, failure isolation, and pool partitioning mechanisms from [Nishtala et al., "Scaling Memcache at Facebook" (USENIX NSDI '13)](https://www.usenix.org/system/files/conference/nsdi13/nsdi13-final170.pdf).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Leases for Stale Sets & Thundering Herds

- **Preventing Stale Sets**: In a distributed look-aside cache serving billions of requests per second, concurrent misses and database updates can cause an older reader to write stale data into Memcache after a newer invalidation has already occurred. Memcached issues a **lease token** on a cache miss (analogous to load-link/store-conditional): if an invalidation arrives for that key before the client calls `set`, the server invalidates the token and rejects the stale `set`.
- **Throttling Thundering Herds**: To stop thousands of clients from simultaneously querying MySQL when a hot key expires or is invalidated, each Memcached server rate-limits lease issuance to **at most one token every 10 seconds per key** by default. Clients arriving within that window receive a special retry notification telling them to wait briefly and re-read from cache instead of hitting the database.

### 2.2 Gutter Failover Pool & Regional Pools

- **Gutter Instead of Consistent-Hash Rebalancing**: When a Memcached server fails, rehashing its keys onto surviving servers risks cascading overload across healthy cache nodes. Instead, clients route misses for unreachable servers to a small dedicated **Gutter** pool whose entries expire quickly (obviating explicit Gutter invalidations), trading brief bounded staleness for database protection and graceful degradation.
- **Regional Pools & Incast Control**: Items with large values and low access rates are moved into shared **regional pools** (avoiding excessive replication across every frontend cluster), while clients use sliding-window flow control to prevent TCP/UDP incast congestion during all-to-all multi-get fanout.

## 3. Architecture & Operational Guardrails

| Hazard                                                  | Root Cause                                                                                           | Guardrail                                                                                                                                    |
| ------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| Stale cache values surviving a database write           | Uncoordinated look-aside `get` -> DB read -> `set` racing with a concurrent delete/invalidation      | Attach monotonic/lease tokens to cache misses and reject `set` calls whose lease was invalidated                                             |
| Database meltdown on hot-key expiry or cache-node crash | Unrestricted concurrent miss refills (thundering herd) or rehashing dead-node keys onto loaded peers | Rate-limit miss-refill leases per key and fail over unreachable cache shards to a short-TTL Gutter pool rather than immediately rehashing    |
| Memory waste on large, infrequently accessed objects    | Replicating low-access large values across every frontend cluster's local cache pool                 | Partition cache workloads into dedicated pools (e.g., shared regional pools for low-churn/large items vs. cluster-local pools for hot items) |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Scaling Memcache at Facebook -- USENIX NSDI '13 (PDF)](https://www.usenix.org/system/files/conference/nsdi13/nsdi13-final170.pdf)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Stale cache values surviving a database write | Uncoordinated look-aside `get` -> DB read -> `set` racing with a concurrent delete/invalidation | Attach monotonic/lease tokens to cache misses and reject `set` calls whose lease was invalidated |
  | Database meltdown on hot-key expiry or cache-node crash | Unrestricted concurrent miss refills (thundering herd) or rehashing dead-node keys onto loaded peers | Rate-limit miss-refill leases per key and fail over unreachable cache shards to a short-TTL Gutter pool rather than immediately rehashing |
  | Memory waste on large, infrequently accessed objects | Replicating low-access large values across every frontend cluster's local cache pool | Partition cache workloads into dedicated pools (e.g., shared regional pools for low-churn/large items vs. cluster-local pools for hot items) |
