# Research Supplement: IETF RFC 3390 -- Increasing TCP's Initial Window

- **Batch / Track**: `21513-b459` / Track B (`B610-B612`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - M. Allman, S. Floyd, C. Partridge, "Increasing TCP's Initial Window", IETF RFC 3390 (Standards Track / Proposed Standard, October 2002): https://www.rfc-editor.org/info/rfc3390/

## 1. Specification Summary

RFC 3390 specifies an optional Standards Track increase to TCP's permitted initial congestion window (IW) from 1-2 segments (as originally bounded in RFC 2581) to between 2 and 4 segments, capped at roughly 4 KB:

```text
IW = min(4 * MSS, max(2 * MSS, 4380 bytes))
```

Key protocol invariants preserved by RFC 3390:

- **Loss window unchanged**: On a retransmission timeout (RTO), the congestion window still resets to the loss window of 1 MSS segment; RFC 3390 increases only the initial window before congestion feedback is observed.
- **SYN/ACK drop fallback**: If the initial SYN or SYN/ACK is lost and retransmitted, the sender must not use the larger initial window and must fall back to 1 segment.

## 2. Performance Motivations

1. **Eliminating the initial delayed-ACK stall**: With `IW = 1`, a receiver implementing RFC 1122 delayed acknowledgments waits 200-500 ms for a second segment before emitting an ACK. Starting with `IW >= 2` allows the receiver to acknowledge immediately upon receiving the second segment.
2. **Short transfer completion**: Small HTTP responses, RPC messages, and email transactions under ~4 KB complete in a single round-trip time (RTT) instead of multiple slow-start RTTs.
3. **High-BDP and satellite links**: Starting at up to 4 segments saves up to 3 RTTs plus the delayed-ACK timeout during initial slow start on long-delay paths.

## 3. Operational Risks and Mitigations

- **Spurious RTOs on very low-bandwidth links**: Injecting a 4-segment burst onto a narrowband link can inflate queuing delay before the first ACK returns, risking premature RTO expiration.
- **Transient router queue bursts**: RFC 3390 notes that Active Queue Management (such as RED) helps absorb short initial bursts across shared bottlenecks without inducing synchronized tail drops.
- **Loss recovery recommendation**: Pairs with Limited Transmit (RFC 3042) so that losses within a small initial window can be recovered via fast retransmit rather than waiting for an RTO.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No transport implementation or runtime code is modified.
