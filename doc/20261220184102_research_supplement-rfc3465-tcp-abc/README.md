# Research Supplement: RFC 3465 -- TCP Congestion Control with Appropriate Byte Counting (ABC)

- **Track / Cells**: Track B (`B604-B606`)
- **Batch**: `21513-b455` (`offset-producer-seat`)
- **Primary Source**: M. Allman, "TCP Congestion Control with Appropriate Byte Counting (ABC)", IETF RFC 3465 (Experimental), February 2003, DOI `https://doi.org/10.17487/RFC3465` ([RFC Editor](https://www.rfc-editor.org/info/rfc3465/))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation and Scope

Classic TCP congestion control (RFC 2581) increases the congestion window (`cwnd`) based on the _number of incoming acknowledgments (ACKs)_ rather than the _number of newly acknowledged bytes_. That ACK-counting rule creates two opposing distortions:

1. **Under-growth under delayed or lost ACKs**: Standard delayed ACKs (RFC 1122, typically one ACK per two full-sized segments) or lost ACKs on the reverse path halve or slow `cwnd` growth during Slow Start and Congestion Avoidance.
2. **Over-growth from misbehaving receivers (ACK division)**: A receiver that sends multiple small ACKs covering fragments of a single segment can artificially accelerate sender `cwnd` growth (Savage et al., 1999).

RFC 3465 specifies **Appropriate Byte Counting (ABC)**, an experimental modification that bases `cwnd` growth on `bytes_acked` (the number of previously unacknowledged bytes covered by each incoming ACK).

## 2. Modified Congestion Window Increase Algorithm

### 2.1 Congestion Avoidance

- Maintain a per-connection `bytes_acked` counter initialized to 0.
- For each incoming ACK covering newly acknowledged data, add the number of newly acknowledged bytes to `bytes_acked`.
- When `bytes_acked >= cwnd`, increment `cwnd` by 1 SMSS (Sender Maximum Segment Size) and decrement `bytes_acked` by `cwnd`.
- When exiting Slow Start or after a Retransmission Timeout (RTO), reset `bytes_acked` to 0 so leftover byte credit does not carry across phases.

### 2.2 Slow Start and Burst Limit `L`

- During Slow Start, instead of increasing `cwnd` by `1 * SMSS` per ACK, increase `cwnd` by `min(N, L)`, where `N` is the number of newly acknowledged bytes in the ACK and `L` is a burst-control upper bound.
- **Choosing `L`**:
  - RFC 3465 recommends `L = 2 * SMSS` during normal Slow Start (matching the standard delayed-ACK cadence while preventing excessive line-rate bursts when a single cumulative ACK covers many segments after ACK loss).
  - Immediately following an RTO, RFC 3465 requires `L = 1 * SMSS` to avoid aggressive microbursts during timeout recovery.

## 3. Advantages, Trade-offs, and Security Implications

- **Advantages**:
  - Restores expected `cwnd` growth rates when receivers use delayed ACKs or when reverse-path ACK loss occurs.
  - Eliminates ACK-division attacks by misbehaving receivers, because splitting a segment's acknowledgment into many tiny ACKs yields the same total `bytes_acked`.
- **Disadvantages and Fairness**:
  - With `L = 2 * SMSS` and delayed ACKs, a sender emits bursts of up to 3 segments per ACK (2 newly freed + 1 from `cwnd` growth) instead of 2, slightly increasing short-term queue pressure at bottleneck routers.
  - Because ABC responds to bytes rather than ACK count, flows using ABC compete more consistently across differing receiver ACK strategies, though RFC 3465 notes the need for care with large `L` values and router buffer sizing.

## 4. Verification Checklist for Integrator Review

- Verify that `https://www.rfc-editor.org/info/rfc3465/` resolves to RFC 3465 (M. Allman, February 2003, Experimental).
- Confirm that Section 2 (`bytes_acked`, Slow Start `min(N, L)`, `L = 2 * SMSS`, RTO `L = 1 * SMSS`) and Section 3 (delayed ACKs, ACK-division mitigation) align with RFC 3465.
