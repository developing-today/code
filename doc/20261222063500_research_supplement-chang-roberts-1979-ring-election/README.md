# Research Supplement: Chang & Roberts (1979) -- Ring Leader Election Algorithm

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track A (`A700-A702`)
- **Primary Paper**: Ernest Chang & Rosemary Roberts (1979), _An Improved Algorithm for Decentralized Extrema-Finding in Circular Configurations of Processes_, Communications of the ACM, Vol. 22, No. 5, pp. 281--283
- **Related Works**: Le Lann (1977) Token Ring Election, Hirschberg & Sinclair (1980) Bidirectional `O(n log n)` Worst-Case Ring Election, Garcia-Molina (1982) Bully Algorithm
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. System Model and Assumptions

- **Topology**: `n` processes arranged in a **unidirectional logical ring** (each process `p_i` knows only its clockwise successor `(i + 1) mod n`).
- **Unique Comparable Identifiers**: Every process holds a globally unique, totally ordered identifier `uid(p_i)`.
- **Communication**: Asynchronous, reliable, FIFO point-to-point channels along ring edges.
- **Fault Model**: Original Chang-Roberts assumes **no process crashes or message loss** during an election round (crash-tolerant adaptations require failure detectors and ring reformation).

## 2. Protocol Mechanics (Selective Forwarding)

Each process maintains a local boolean `participant` (initially `false`) and `leader_id` (initially `None`).

1. **Initiation**: Any process `p` detecting the need for an election sets `participant = true` and sends `ELECTION(uid(p))` clockwise to its successor.
2. **Receiving `ELECTION(m)` at process `p`**:
   - **Case `m > uid(p)`**: Forward `ELECTION(m)` clockwise and set `participant = true`.
   - **Case `m < uid(p)`**:
     - If `participant == false`: set `participant = true` and send `ELECTION(uid(p))` clockwise (substituting its own higher UID).
     - If `participant == true`: **discard** `ELECTION(m)` without forwarding (key optimization over Le Lann's `O(n^2)` all-forward protocol).
   - **Case `m == uid(p)`**: `p`'s own UID has completed a full circuit around the ring without encountering any higher UID. Therefore `p` is the unique maximum; `p` sets `participant = false`, sets `leader_id = uid(p)`, and sends `ELECTED(uid(p))` clockwise.
3. **Receiving `ELECTED(L)` at process `p`**:
   - If `L != uid(p)`: set `leader_id = L`, set `participant = false`, and forward `ELECTED(L)` clockwise.
   - If `L == uid(p)`: the announcement has completed a full circuit; stop forwarding. Election terminates.

## 3. Complexity Analysis

| Metric            | Best Case                        | Average Case (Random UID Permutation) | Worst Case (Reverse-Sorted Ring) |
| :---------------- | :------------------------------- | :------------------------------------ | :------------------------------- |
| Election Messages | `n` (single initiator = max UID) | `O(n ln n)` (`~ n * H_n`)             | `n(n + 1)/2` (`O(n^2)`)          |
| Elected Messages  | `n`                              | `n`                                   | `n`                              |
| Total Messages    | `2n`                             | `O(n log n)`                          | `O(n^2)`                         |
| Time (Rounds)     | `2n`                             | `O(n)`                                | `3n - 1`                         |

### 3.1 Intuition for `O(n ln n)` Average vs. `O(n^2)` Worst Case

- Under a uniformly random arrangement of UIDs around the ring with all `n` nodes initiating simultaneously, the `k`-th largest UID travels an expected `n / k` hops before hitting one of the `k - 1` larger UIDs and being dropped. Summing `n / k` for `k = 1..n` yields `n * H_n = O(n ln n)`.
- If UIDs are arranged in **strictly decreasing** order clockwise (`n, n-1, ..., 1`) and all nodes initiate concurrently, UID `k` travels `k` hops before reaching `n`, yielding `sum(1..n) = n(n+1)/2` election messages.

## 4. Safety, Liveness, and Practical Limitations

- **Safety (Uniqueness)**: Because UIDs are strictly unique and only a message with `m == uid(p)` that survived every other node `q` (meaning `uid(p) > uid(q)` for all `q != p`) triggers `ELECTED(uid(p))`, at most one process can ever declare itself leader.
- **Liveness (Termination)**: Assuming no node crashes or link drops, the maximum UID `u_max` is never discarded by any node, so `ELECTION(u_max)` traverses the ring in `n` hops and `ELECTED(u_max)` follows in `n` hops.
- **Limitations**: Vulnerable to single-node crash (breaks the ring), assumes static membership, and requires `O(n)` latency even in small rings compared to all-to-all protocols.

## 5. Implementation & Audit Checklist for Spec-Gen

- Verify the `participant` flag is reset to `false` upon receiving `ELECTED(L)` so subsequent elections after ring reconfiguration are not suppressed.
- Ensure `m < uid(p)` drops the message when `participant == true` rather than emitting duplicate `ELECTION(uid(p))` messages.
- Enforce strict total ordering on node identifiers (e.g., `(epoch, node_id)` or UUIDv7/lexicographic tie-break) so no two nodes share `uid`.
- Guard production ring deployments with heartbeat-based successor failover and epoch numbers to reject stale `ELECTION`/`ELECTED` messages from partitioned rounds.
