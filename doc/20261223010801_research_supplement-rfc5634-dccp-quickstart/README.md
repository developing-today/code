# Research Supplement: RFC 5634 -- Quick-Start for DCCP

- **Batch**: `21513-b561` (Track B, items `B745-B747`)
- **Primary References**:
  - [RFC 5634 Info Page](https://www.rfc-editor.org/info/rfc5634/)
  - [IETF Datatracker History for RFC 5634](https://datatracker.ietf.org/doc/rfc5634/history/)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Protocol Scope and Transport Option

RFC 5634 (Experimental, August 2009, G. Fairhurst and A. Sathiaseelan) specifies how the Quick-Start congestion-control startup mechanism integrates with the Datagram Congestion Control Protocol (DCCP) without modifying Quick-Start router behavior. To carry Quick-Start feedback back to the sender, Section 2.2.1 defines a required DCCP Header option -- the Quick-Start Response Option -- which end hosts must support to use Quick-Start on DCCP flows.

## 2. Per-CCID Integration (CCID 2, CCID 3, and CCID 4)

Because DCCP supports pluggable Congestion Control IDs (CCIDs), RFC 5634 adapts Quick-Start separately for window-based and rate-based profiles:

1. **CCID 2 (TCP-like, RFC 4341)**: A sender may issue a Quick-Start Request to determine whether it is safe to jump to a larger initial `cwnd` for faster startup. Upon receiving a Quick-Start Request, the receiver must emit a Quick-Start Response immediately even if constrained by the normal ACK Ratio. If no feedback arrives by the end of the Quick-Start Validation Phase, the sender resets `cwnd` to half the recorded previous `cwnd` and enters congestion avoidance.
2. **CCID 3 (TFRC rate-based, RFC 4342) and CCID 4**: When granted `QS_sendrate`, a CCID 3 sender may raise its sending rate (and must not reduce it below the current rate) while strictly pacing Quick-Start packets across the next RTT. Because CCID 3 and CCID 4 receivers already transmit feedback at least once per RTT, Quick-Start does not materially increase reverse-path control overhead.

## 3. Validation, Loss Handling, and Feedback Granularity

RFC 5634 specifies explicit fallbacks when no Quick-Start Response arrives, when packet loss occurs during Quick-Start Mode or the Validation Phase, and when mobility, signaled path changes, or Path MTU Discovery interact with the flow. It also notes that DCCP's less frequent feedback intervals (up to half a `cwnd` for CCID 2, or once per RTT for CCID 3 and CCID 4) can introduce slight overrun compared to per-packet TCP feedback, making pacing and validation bounds critical.

## 4. Relevance to developing-today/code

For high-throughput datagram transports and adaptive rate controllers in `developing-today/code`:

1. Explicit request/response validation phases prevent optimistic startup rates from persisting when reverse-path feedback stalls.
2. Separating pacing requirements for rate-based profiles from window-based `cwnd` resets avoids burst-induced queue spikes during flow startup.
