# Track A Supplement (A67-A69): Consistent Hashing with Bounded Loads (CH-BL) & Cache Hotspot Mitigation

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems, Consensus, Replication & Messaging) -- `A67`, `A68`, `A69`
- **Created**: 2026-12-12T06:45:30Z

## 1. Scope & Motivation

Classic consistent hashing (Karger et al., 1997) minimizes key movement when
cache or storage nodes join or leave, but it ignores instantaneous per-node load.
A single viral key or skewed arc length can overload one backend server while
peer nodes sit idle. Consistent Hashing with Bounded Loads (Mirrokni, Thorup,
and Zadimoghaddam, 2016/2018) adds a strict per-server load ceiling while
preserving high cache affinity and low churn.

## 2. Bounded-Load Ring Mechanics (`A67`)

Given `n` active requests (or balls) distributed across `k` servers (or bins)
and a balance parameter `epsilon > 0`:

- **Per-server load cap**: `C = ceil((1 + epsilon) * (n / k))`.
- **Assignment rule**: Hash the key to its position on the unit ring and walk
  clockwise to the first server whose current load is `< C`.
- **Dynamic server changes**: Adding or removing a server still shifts keys
  locally along the ring without rehashing unrelated partitions.

In production deployments (Google Cloud Pub/Sub and Vimeo's HAProxy load
balancing), bounding loads eliminated hot-node saturation and cut Vimeo's origin
cache bandwidth by nearly 8x compared to naive balancing.

Primary references:

- Google Research Blog -- Consistent Hashing with Bounded Loads: https://research.google/blog/consistent-hashing-with-bounded-loads/
- Mirrokni, Thorup, Zadimoghaddam -- Consistent Hashing with Bounded Loads (arXiv:1608.01350): https://arxiv.org/pdf/1608.01350
- AAAI -- Revisiting Consistent Hashing with Bounded Loads: https://ojs.aaai.org/index.php/AAAI/article/view/16517/16324

## 3. Tuning `epsilon`, Virtual Nodes & Cascaded Overflow (`A68`)

- **Choosing `epsilon` (typically `0.25` to `1.0`, i.e., `1.25x` to `2.0x` average)**:
  Smaller `epsilon` enforces tighter uniformity across servers but increases
  clockwise spillover (lower single-node cache hit rate); larger `epsilon`
  maximizes cache locality at the cost of higher peak per-node load.
- **Virtual Nodes (`O(log k)`)**: Placing multiple virtual points per physical
  server smooths ring arc lengths and reduces the probability of cascaded
  clockwise overflow chains.
- **Hot-Key Replication**: When a single key exceeds one server's capacity `C`,
  bounded loads naturally spill excess concurrent requests for that key onto the
  next clockwise neighbor(s) without triggering global remapping.

## 4. Load-Balancing Guidelines for ID (`A69`)

1. **Use Bounded Loads for Stateful Caches & Read-Heavy Edge Pools**: Adopt
   consistent hashing with a `1.25x`-`1.5x` load bound (e.g., HAProxy
   `hash-balance-factor 125`) so hot documents or tenant bursts never tip over a
   single cache replica.
2. **Combine with Short TTL Eviction on Overflow Nodes**: Ensure spilled hot-key
   copies expire promptly once traffic subsides so memory is not wasted across
   neighboring nodes.
3. **Measure Load From In-Flight Requests, Not Static Key Counts**: Track active
   concurrency per backend when enforcing `C` so unequal request costs are
   balanced accurately.
