# Research Supplement: RFC 9406 -- HyStart++: Modified Slow Start for TCP (B538-B540)

- **Batch**: `21513-b405` (`offset-producer-seat`)
- **Track**: Track B (`B538-B540`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `8e9c9fcb75d1720e78df70117cc0a27db7df041d`
- **Primary Source**:
  - IETF RFC 9406 (Proposed Standard, May 2023, P. Balasubramanian, Y. Huang, M. Olson): https://www.rfc-editor.org/info/rfc9406/

## 1. Specification Summary

**RFC 9406** (_HyStart++: Modified Slow Start for TCP_, Standards Track, May 2023) defines **HyStart++**, a refinement of standard TCP slow start designed to avoid the heavy packet loss caused when exponential `cwnd` growth overshoots a path's bottleneck capacity. Although specified for TCP, RFC 9406 explicitly notes that HyStart++ applies equally to other slow-start transports such as **QUIC (RFC 9002)** and **SCTP (RFC 9260)**.

## 2. Algorithm Mechanics and Conservative Slow Start (CSS)

1. **Round-Based Minimum RTT Tracking**: HyStart++ segments transmission into rounds via sequence numbers (`windowEnd = SND.NXT`; a round ends when `windowEnd` is acknowledged) and tracks `currentRoundMinRTT`, `lastRoundMinRTT`, and `rttSampleCount` per round.
2. **Delay-Increase Exit Heuristic**: When enough RTT samples (`N_RTT_SAMPLE`) are collected in a round and `currentRoundMinRTT` increases beyond a clamped threshold derived from `lastRoundMinRTT` (`MIN_RTT_THRESH` to `MAX_RTT_THRESH`, scaled by `MIN_RTT_DIVISOR`), HyStart++ transitions out of standard slow start into **Conservative Slow Start (CSS)** rather than jumping immediately into congestion avoidance.
3. **Jitter Mitigation via CSS**: CSS reduces the `cwnd` growth rate by `CSS_GROWTH_DIVISOR` for up to `CSS_ROUNDS` rounds and records `cssBaselineMinRtt`.
   - If `currentRoundMinRTT` drops below `cssBaselineMinRtt` during CSS (after at least `N_RTT_SAMPLE` samples), the earlier RTT spike is classified as transient jitter rather than queue buildup, and the connection **resumes standard slow start**.
   - If RTT inflation persists through `CSS_ROUNDS` rounds, the connection exits to congestion avoidance (`ssthresh = cwnd`).
   - Any packet loss or ECN marking during standard slow start or CSS immediately transitions to congestion avoidance (`ssthresh = cwnd`).
4. **Recommended Tuning Constants (Section 4.3)**:
   - `MIN_RTT_THRESH = 4 msec`
   - `MAX_RTT_THRESH = 16 msec`
   - `MIN_RTT_DIVISOR = 8`
   - `N_RTT_SAMPLE = 8`
   - `CSS_GROWTH_DIVISOR = 4`
   - `CSS_ROUNDS = 5`
   - `L = infinity` if paced, `L = 8` if non-paced.
5. **Security Posture**: HyStart++ inherits RFC 5681 slow-start security considerations (an on-path attacker dropping packets or ACKs can still trigger premature exit), while remaining immune to ACK-division attacks because `cwnd` grows based on newly acknowledged bytes rather than ACK count.

## 3. Relevance to `developing-today/code`

- **Transport & Network Simulation (`id-netsim`)**: Implementing or testing HyStart++'s CSS state machine (`slow start <-> CSS -> congestion avoidance`) provides a crisp, parameterized benchmark for validating RTT-jitter resilience and burst-loss prevention in simulated QUIC/TCP paths.
