# Research Supplement: Pastry P2P Prefix Routing (Middleware 2001)

- **Batch**: `21513-b347` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A460`-`A462`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: A. Rowstron and P. Druschel, _Pastry: Scalable, decentralized object location and routing for large-scale peer-to-peer systems_, IFIP/ACM International Conference on Distributed Systems Platforms (Middleware 2001), LNCS 2218, pp. 329-350 -- https://doi.org/10.1007/3-540-45518-3_18

## 1. NodeId Space and Three-Table Routing State (A460)

Pastry assigns every node a uniformly distributed 128-bit **nodeId** (circular namespace `0 .. 2^128 - 1`), interpreted as a sequence of digits in base `2^b` (typically `b = 4`, giving 32 hexadecimal digits). Every node maintains three compact state structures totaling `O(log_{2^b} N)` entries:

1. **Leaf Set (`L`)**: Holds the `|L|/2` numerically closest larger nodeIds and `|L|/2` numerically closest smaller nodeIds (typically `|L| = 16` or `32`). The leaf set guarantees **exact delivery** once a message enters the destination's numeric neighborhood and provides natural replication targets.
2. **Routing Table (`R`)**: Organized into `ceil(log_{2^b} N)` rows and `2^b - 1` columns. Entry `R[l][d]` stores a node whose nodeId shares the first `l` digits with the local nodeId and whose `(l+1)`-th digit equals `d`. Among multiple qualifying nodes, Pastry selects one that is **closest in network proximity** (e.g., lowest RTT/hop count).
3. **Neighborhood Set (`M`)**: Holds `|M|` (typically `2^b` or `2 * 2^b`) nodes closest to the local node according to the scalar proximity metric. `M` is not used in normal routing; it preserves locality during node joins and repairs.

## 2. Prefix-Based Routing Algorithm and Convergence Guarantees (A461)

When a node with nodeId `A` receives a message destined for key `D`:

1. **Leaf-Set Check**: If `D` falls within the numeric range `[L_{-|L|/2}, L_{+|L|/2}]`, forward directly to the leaf-set member `L_i` numerically closest to `D` (if `A` itself is closest, deliver locally).
2. **Routing-Table Prefix Match**: Otherwise, let `l = shl(D, A)` be the length of the shared prefix (in base-`2^b` digits) between `D` and `A`, and `D_l` be the `l`-th digit of `D`. If `R[l][D_l]` is populated, forward to `R[l][D_l]`, strictly increasing the matched prefix length by at least 1 digit.
3. **Rare Fallback**: If `R[l][D_l]` is empty or unreachable, forward to any node `T` in `L union R union M` that shares a prefix of at least length `l` with `D` (`shl(T, D) >= l`) and is numerically closer to `D` than `A` (`|T - D| < |A - D|`).

Because every hop either strictly increases the shared prefix length or strictly reduces numeric distance within the same prefix length, Pastry is **loop-free** and converges in `ceil(log_{2^b} N)` expected hops under normal conditions and remains routable even under simultaneous failures of up to `|L|/2 - 1` adjacent nodes.

## 3. Locality-Aware Joins, Failure Repair, and Spec-Gen Invariants (A462)

- **Locality-Preserving Join**: A joining node `X` contacts a physically nearby bootstrap node `A` and routes a `JOIN(X)` message toward key `X`. Every intermediate node `Z_i` along the path sends its `i`-th routing table row to `X`; the destination `Z` sends its leaf set `L`, and `A` sends its neighborhood set `M`. Because `A` is physically close to `X`, `A`'s row 0 entries are already near `X`, and successive rows inherit proximity inductively.
- **Lazy Leaf-Set & Routing-Table Repair**: When a leaf-set member fails, the node asks the farthest live leaf on that side for its leaf set to fill the gap. When a routing-table entry `R[l][d]` fails, the node probes peers in the same row `l` (then row `l+1`) for an alternative entry at column `d`.
- **Routing & State-Machine Test Targets**:
  1. Verify loop-freedom: every forwarding step strictly increases `shl(node, D)` or preserves `shl(node, D)` while strictly decreasing circular distance `|node - D|`.
  2. Verify leaf-set boundary wraparound across `0` / `2^128 - 1` in modular circular distance calculations.
  3. Verify fallback forwarding terminates at the local node when no member in `L union R union M` is numerically closer to `D`.
  4. Verify hop-count distribution stays bounded by `ceil(log_{2^b} N)` across uniformly random 128-bit nodeIds.
- **Primary Source**: A. Rowstron and P. Druschel, _Pastry: Scalable, decentralized object location and routing for large-scale peer-to-peer systems_, IFIP/ACM International Conference on Distributed Systems Platforms (Middleware 2001), LNCS 2218, pp. 329-350 -- https://doi.org/10.1007/3-540-45518-3_18
