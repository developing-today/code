# Track A Supplement (A64-A66): Distributed Rate Limiting Algorithms -- Windows, Token Bucket & GCRA

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems, Consensus, Replication & Messaging) -- `A64`, `A65`, `A66`
- **Created**: 2026-12-12T05:35:30Z

## 1. Scope & Motivation

Public APIs, authentication endpoints, and multi-tenant ingest pipelines require
distributed rate limiters that protect downstream databases from overload while
remaining fair under bursty traffic. Naive fixed-window counters allow 2x traffic
spikes across window boundaries, while naive leaky-bucket implementations require
fragile background drip processes.

## 2. Algorithm Comparison (`A64`)

| Algorithm                      | State per Key                  | Boundary Burst Behavior               | Background Process | Trade-Off Summary                                                   |
| ------------------------------ | ------------------------------ | ------------------------------------- | ------------------ | ------------------------------------------------------------------- |
| **Fixed Window Counter**       | 1 integer + TTL                | Allows up to 2x limit across boundary | None               | Simplest, but vulnerable to edge-of-window bursts                   |
| **Sliding Window Log**         | Sorted set of timestamps       | Exact rolling window                  | None               | Exact, but O(N) memory per key under high RPS                       |
| **Token Bucket (Lazy Refill)** | Tokens + last-refill timestamp | Controlled by bucket capacity `B`     | None               | Smooth refill with explicit burst allowance                         |
| **GCRA (Generic Cell Rate)**   | Single timestamp (`TAT`)       | Controlled by delay tolerance `tau`   | None               | Equivalent to leaky/token bucket in O(1) space with a single scalar |

Primary references:

- Brandur, "Rate Limiting, Cells, and GCRA": https://brandur.org/rate-limiting
- Brandur, "Service Limits" (`redis-cell` / `CL.THROTTLE`): https://brandur.org/service-limits
- Generic cell rate algorithm (GCRA) overview: https://en.wikipedia.org/wiki/Generic_cell_rate_algorithm

## 3. GCRA Math & Single-Timestamp State (`A65`)

Given a sustained rate of `R` requests per period `P` and maximum burst `B`:

- **Emission interval**: `T = P / R` (ideal spacing between requests).
- **Delay tolerance**: `tau = T * B` (accumulated burst credit).
- **Theoretical Arrival Time (`TAT`)**: Stored as a single timestamp per key.

When a request arrives at time `t`:

1. Compute `allow_at = TAT - tau`.
2. If `t < allow_at`, **deny** the request and return `Retry-After = allow_at - t`.
3. Otherwise **allow** the request and update `new_TAT = max(t, TAT) + T` (setting
   key TTL to `new_TAT - t` so idle keys self-expire).

Because GCRA updates `TAT` lazily on each request, it needs zero background drip
workers and only one atomic compare-and-set (or Redis Lua / module) operation per
request.

## 4. Distributed Rate-Limiting Guidelines for ID (`A66`)

1. **Eliminate Multi-Node Clock Skew**: Never mix local wall-clock timestamps from
   different application nodes into a shared `TAT` store; use the central store's
   authoritative clock (such as Redis `TIME` inside an atomic script) to prevent
   false lockouts.
2. **Expose Deterministic Client Backoff**: Return `Retry-After` derived directly
   from `allow_at - t` so well-behaved clients back off without polling storms.
3. **Separate Auth/Security Limits from API Quota Limits**: Apply stricter,
   low-burst GCRA policies on login/token endpoints and higher-burst policies on
   read-heavy interactive APIs.
   | Algorithm | State per Key | Boundary Burst Behavior | Background Process | Trade-Off Summary |
   | --- | --- | --- | --- | --- |
   | **Fixed Window Counter** | 1 integer + TTL | Allows up to 2x limit across boundary | None | Simplest, but vulnerable to edge-of-window bursts |
   | **Sliding Window Log** | Sorted set of timestamps | Exact rolling window | None | Exact, but O(N) memory per key under high RPS |
   | **Token Bucket (Lazy Refill)** | Tokens + last-refill timestamp | Controlled by bucket capacity `B` | None | Smooth refill with explicit burst allowance |
   | **GCRA (Generic Cell Rate)** | Single timestamp (`TAT`) | Controlled by delay tolerance `tau` | None | Equivalent to leaky/token bucket in O(1) space with a single scalar |
