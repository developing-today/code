# Research Supplement: RFC 4342 -- DCCP Congestion Control ID 3 (TFRC)

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track B (`B694-B696`)
- **Batch**: `21513-b522` (`code-producer-seat`)
- **Canonical Sources**:
  - RFC 4342 (Profile for Datagram Congestion Control Protocol (DCCP) Congestion Control ID 3: TCP-Friendly Rate Control (TFRC)): https://www.rfc-editor.org/rfc/rfc4342
  - RFC 5348 (TCP Friendly Rate Control (TFRC): Protocol Specification): https://www.rfc-editor.org/rfc/rfc5348
  - RFC 4340 (Datagram Congestion Control Protocol (DCCP)): https://www.rfc-editor.org/rfc/rfc4340

## Overview

RFC 4342 specifies **CCID 3** (Congestion Control Identifier 3) for DCCP (RFC 4340), implementing **TCP-Friendly Rate Control (TFRC)** for unicast, unreliable datagram flows that require a **smooth sending rate** rather than TCP's abrupt AIMD sawtooth halving (such as streaming media, VoIP, and real-time telemetry). CCID 3 trades slower bandwidth ramp-up for bounded rate variance while remaining reasonably fair to competing TCP flows over longer timescales.

## Rate-Based Control Mechanics

1. **Receiver-Measured Loss Event Rate (`p`)**: Rather than counting individual dropped packets directly, the CCID 3 receiver groups consecutive losses within a single RTT into a single **loss event** and computes a weighted average loss interval (`p`) reported back via the `Loss Event Rate` DCCP option (option type 192).
2. **Receive Rate (`X_recv`) and RTT Estimation**: The receiver also reports its measured receive rate (`Receive Rate`, option type 194) and elapsed time (`Elapsed Time`, option type 6) once per RTT; the sender estimates RTT using DCCP timestamps and enforces a `nofeedback` timer (initially 2 seconds, then `max(4 * R, 2 * s / X)`).
3. **Throughput Equation**: Using the TCP Reno throughput equation (RFC 3448 / RFC 5348) parameterized by packet size `s`, round-trip time `R`, retransmission timeout `t_RTO`, and loss event rate `p`, the sender computes `X_calc` and caps its paced sending rate `X` at `min(X_calc, 2 * X_recv)` (with slow start doubling `X` until the first loss event).

## Operational Considerations

- **Packet-Pacing Requirement**: Because CCID 3 is rate-based rather than window-based, senders must pace outgoing datagrams smoothly across each RTT using high-resolution timers rather than emitting bursts.
- **ECN Compatibility**: CCID 3 supports ECN-marked packets as congestion events equivalent to packet loss in the receiver's loss-interval calculation, avoiding unnecessary queue drops on ECN-enabled paths.
