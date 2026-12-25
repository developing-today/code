# Research Supplement: RFC 7496 -- Additional Policies for PR-SCTP

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track B (`B724-B726`)
- **Batch**: `21513-b545` (`code-producer-seat`)
- **Primary Source**:
  - M. Tuexen, R. Seggelmann, R. Stewart, S. Loreto (April 2015), _Additional Policies for the Partially Reliable Stream Control Transmission Protocol Extension_, IETF RFC 7496: https://www.rfc-editor.org/info/rfc7496/

## 1. Relationship to RFC 3758 and Scope (B724)

The Partially Reliable SCTP (PR-SCTP) extension (`RFC 3758`) defines the wire-level `FORWARD-TSN` mechanism allowing an SCTP sender to abandon user messages before reliable delivery completes, while specifying only a single initial policy ("Timed Reliability"). `RFC 7496` extends PR-SCTP with two additional sender-side abandonment policies that require no new wire protocol chunks beyond `RFC 3758`:

- **Dependency**: Implementing either policy in `RFC 7496` requires support for `RFC 3758` PR-SCTP.
- **Optionality**: Supporting `RFC 7496` policies is optional for `RFC 3758` implementations; because abandonment decisions are purely sender-side, interoperability depends only on peer support for `FORWARD-TSN` (or `I-FORWARD-TSN` when interleaved).

## 2. Sender-Side Abandonment Policies (B725)

### Limited Retransmissions Policy (Section 3.1)

- **Parameter**: A maximum retransmission count `max_retrans` associated with a user message.
- **Behavior**: The sender abandons the user message once the number of retransmissions of any of its `DATA` chunks would exceed `max_retrans`.
- **Special Case (`max_retrans = 0`)**: Provides "send once, never retransmit" semantics useful for real-time telemetry, media frames, or WebRTC data channels configured with `maxRetransmits`.
- **Contrast with Timed Reliability**: Unlike wall-clock lifetime timers, retransmission limits bound loss-recovery attempts deterministically independent of RTT fluctuations.

### Priority Policy (Section 3.2)

- **Parameter**: A numeric priority value assigned to each user message (higher priority messages are preserved over lower priority messages).
- **Behavior**: When the sender's send buffer becomes constrained and space is required for incoming or higher-priority messages, the sender abandons lower-priority user messages to free buffer capacity.
- **Use Case**: Enables graceful load shedding under congestion without dropping high-priority control or state-sync messages on the same association.

## 3. Socket API Extensions (Section 4, Extending RFC 6458) and Congestion Safety (B726)

`RFC 7496` extends the SCTP Sockets API (`RFC 6458`) at socket level `IPPROTO_SCTP` with policy constants and three socket options (plus `sctp_opt_info()` support):

1. **`SCTP_PR_STREAM_STATUS` (`getsockopt()` only)**:
   - Queries abandoned message/byte statistics for a specific outgoing stream and PR-SCTP policy (`sprstat_policy`).
   - `sprstat_policy` MUST NOT be `SCTP_PR_SCTP_NONE`; specifying `SCTP_PR_SCTP_ALL` returns aggregate counts across all PR-SCTP policies on that stream.
2. **`SCTP_PR_ASSOC_STATUS` (`getsockopt()` only)**:
   - Queries association-wide abandoned message/byte counts filtered by `sprstat_policy` (same `SCTP_PR_SCTP_NONE` prohibition and `SCTP_PR_SCTP_ALL` aggregation rule).
3. **`SCTP_PR_SUPPORTED` (`getsockopt()` / `setsockopt()`)**:
   - Controls or queries whether PR-SCTP is enabled for future associations.
   - `SCTP_FUTURE_ASSOC` is permitted; specifying `SCTP_CURRENT_ASSOC` or `SCTP_ALL_ASSOC` returns an error because PR-SCTP capability is negotiated at association setup.

### Congestion Control and Security Invariant (Section 5)

`RFC 7496` explicitly notes that abandoning messages under any PR-SCTP policy **does not** permit a sender to behave more aggressively toward network congestion than standard SCTP. Dropped or abandoned packets still reflect congestion signals and must not bypass congestion-window reduction or pacing rules.

## 4. Engineering Takeaways for Transport Specifications

- **Explicit Policy Enum Validation**: Reject `SCTP_PR_SCTP_NONE` in status queries and validate association-scope flags (`SCTP_FUTURE_ASSOC` only for `SCTP_PR_SUPPORTED`) at API boundaries.
- **Congestion Coupling**: Track abandoned `DATA` chunks separately from delivery retries so that `max_retrans = 0` or priority shedding never inflates `cwnd` or masks packet-loss signals.
- **Observability**: Expose per-stream and per-association abandonment counters (`SCTP_PR_STREAM_STATUS` / `SCTP_PR_ASSOC_STATUS`) so applications can detect silent load shedding under buffer pressure.
